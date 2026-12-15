package todo

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"os"
	"strings"

	"github.com/DashDashGoApp/Dash-Go/app/internal/fileio"
)

// retiredTodoSettingKeys are the `settings.todo` keys only Microsoft To Do sync
// used. Dash-Go 2.0.1 removes them so no client can read a stale sync mode or
// application (client) ID.
var retiredTodoSettingKeys = []string{"syncMode", "clientId", "inboundSyncSeconds", "cadence", "source"}

// retiredTodoCacheKeys mark a list cache written while Microsoft sync was
// available (delta cursors, the outbound queue, sync results and per-task sync
// flags). A cache carrying none of them is left byte-for-byte untouched.
var retiredTodoCacheKeys = [][]byte{
	[]byte(`"deltaLink"`), []byte(`"pendingOps"`), []byte(`"lastSyncAt"`), []byte(`"lastError"`),
	[]byte(`"_pending"`), []byte(`"_syncFailed"`), []byte(`"_cloudIgnored"`),
}

// RetireMicrosoftSyncResult says what one RetireMicrosoftSync pass changed.
type RetireMicrosoftSyncResult struct {
	TokenRemoved    bool
	SettingsCleared []string
	ListsConverted  []string
	CachesRewritten int
	IndexRewritten  bool
}

// Changed reports whether the pass touched anything on disk.
func (r RetireMicrosoftSyncResult) Changed() bool {
	return r.TokenRemoved || len(r.SettingsCleared) > 0 || len(r.ListsConverted) > 0 || r.CachesRewritten > 0 || r.IndexRewritten
}

// RetireMicrosoftSync turns whatever a pre-2.0.1 install left behind for
// Microsoft To Do sync into plain local state. It is idempotent and runs once
// per server start:
//
//   - the saved Microsoft sign-in (refresh/access token, account, application
//     ID) in the legacy token file is deleted;
//   - the sync-only `settings.todo` keys are removed;
//   - every Microsoft-origin list becomes a local list that keeps its ID, name,
//     mappings and items, and the list index drops its delta cursor;
//   - each list cache drops its delta cursor, unsent outbound queue, sync
//     status and per-task sync flags.
//
// Items stay exactly as the dashboard last saw them: a queued create/update is
// already applied to the local copy and a queued delete already removed it, so
// dropping the queue loses nothing on this device.
func (a *Service) RetireMicrosoftSync() (RetireMicrosoftSyncResult, error) {
	var result RetireMicrosoftSyncResult
	var errs []error

	if a.legacyTokenFile != "" {
		switch err := os.Remove(a.legacyTokenFile); {
		case err == nil:
			result.TokenRemoved = true
		case !errors.Is(err, os.ErrNotExist):
			errs = append(errs, fmt.Errorf("remove the saved Microsoft sign-in: %w", err))
		}
		_ = os.Remove(a.legacyTokenFile + ".tmp")
	}

	if cleared, err := a.retireTodoSettings(); err != nil {
		errs = append(errs, err)
	} else {
		result.SettingsCleared = cleared
	}

	converted, indexRewritten, err := a.retireTodoListsIndex()
	if err != nil {
		errs = append(errs, err)
	}
	result.ListsConverted, result.IndexRewritten = converted, indexRewritten

	for _, item := range a.readTodoListsIndex().Lists {
		rewritten, err := a.retireTodoListCache(item.ID)
		if err != nil {
			errs = append(errs, err)
			continue
		}
		if rewritten {
			result.CachesRewritten++
		}
	}
	if result.Changed() {
		log.Printf("todo: retired Microsoft To Do sync (token removed=%t, settings cleared=%v, lists converted to local=%d, caches rewritten=%d)",
			result.TokenRemoved, result.SettingsCleared, len(result.ListsConverted), result.CachesRewritten)
	}
	return result, errors.Join(errs...)
}

func (a *Service) retireTodoSettings() ([]string, error) {
	present := []string{}
	for _, key := range retiredTodoSettingKeys {
		if _, ok := a.todoSettings()[key]; ok {
			present = append(present, key)
		}
	}
	if len(present) == 0 {
		return nil, nil
	}
	if _, err := a.writeTodoSettings(func(todo map[string]any) {
		for _, key := range retiredTodoSettingKeys {
			delete(todo, key)
		}
	}); err != nil {
		return nil, fmt.Errorf("clear Microsoft To Do settings: %w", err)
	}
	return present, nil
}

// retireTodoListsIndex rewrites `_lists.json` only when it still carries a
// Microsoft-origin list or a list delta cursor. A list without `origin` whose
// ID does not start with `local-` was written by a release before `origin`
// existed and was a Microsoft list.
func (a *Service) retireTodoListsIndex() ([]string, bool, error) {
	b, err := os.ReadFile(a.todoIndexPath())
	if errors.Is(err, os.ErrNotExist) {
		return nil, false, nil
	}
	if err != nil {
		return nil, false, fmt.Errorf("read the list index: %w", err)
	}
	var raw struct {
		DeltaLink string         `json:"deltaLink"`
		Lists     []todoListInfo `json:"lists"`
	}
	if err := json.Unmarshal(b, &raw); err != nil {
		// A corrupt index already falls back to the default local lists.
		return nil, false, nil
	}
	converted := []string{}
	for _, item := range raw.Lists {
		origin := strings.ToLower(strings.TrimSpace(item.Origin))
		legacy := origin == "" && !strings.HasPrefix(strings.TrimSpace(item.ID), "local-")
		if origin == "microsoft" || legacy {
			converted = append(converted, strings.TrimSpace(item.ID))
		}
	}
	if len(converted) == 0 && raw.DeltaLink == "" {
		return nil, false, nil
	}
	if err := a.writeTodoListsIndex(todoListsIndex{Lists: raw.Lists}); err != nil {
		return nil, false, fmt.Errorf("convert Microsoft lists to local lists: %w", err)
	}
	return converted, true, nil
}

func (a *Service) retireTodoListCache(listID string) (bool, error) {
	b, err := os.ReadFile(a.todoListPath(listID))
	if err != nil {
		return false, nil
	}
	stale := false
	for _, key := range retiredTodoCacheKeys {
		if bytes.Contains(b, key) {
			stale = true
			break
		}
	}
	if !stale {
		return false, nil
	}
	var probe map[string]json.RawMessage
	if json.Unmarshal(b, &probe) != nil {
		// Leave an undecodable cache alone rather than replace it with an empty list.
		return false, nil
	}
	unlock := a.todoListLock(listID)
	defer unlock()
	cache := a.readTodoListCache(listID)
	if err := fileio.WriteJSON(a.todoListPath(listID), cache); err != nil {
		return false, fmt.Errorf("rewrite list %s as local: %w", listID, err)
	}
	return true, nil
}
