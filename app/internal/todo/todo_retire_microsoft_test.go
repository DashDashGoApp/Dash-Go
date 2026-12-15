package todo

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// seed2_0_0MicrosoftState writes the on-disk shape a 2.0.0 install linked to
// Microsoft To Do leaves behind: a token file, sync settings, a Microsoft list
// (plus a legacy origin-less one) with delta cursors, an unsent outbound queue
// and per-task sync flags.
func seed2_0_0MicrosoftState(t *testing.T, service *Service) {
	t.Helper()
	if err := os.WriteFile(service.legacyTokenFile, []byte(`{"account":"someone@example.invalid","clientId":"00000000-0000-0000-0000-000000000000","refreshToken":"r","accessToken":"a"}`), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := service.WriteSettings(func(todo map[string]any) {
		todo["syncMode"] = "microsoft"
		todo["source"] = "local"
		todo["clientId"] = "00000000-0000-0000-0000-000000000000"
		todo["inboundSyncSeconds"] = 25
		todo["cadence"] = map[string]any{}
		todo["map"] = map[string]any{"todo": "AAMkRemoteTodo", "grocery": LocalGroceryListID}
		todo["dashboardDock"] = true
	}); err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(service.todoDir, 0700); err != nil {
		t.Fatal(err)
	}
	index := `{"deltaLink":"https://graph.microsoft.com/v1.0/me/todo/lists/delta?$deltatoken=x","lists":[` +
		`{"id":"AAMkRemoteTodo","displayName":"Family To Do","origin":"microsoft","wellknownName":"defaultList"},` +
		`{"id":"AAMkLegacyNoOrigin","displayName":"Old Shared"},` +
		`{"id":"local-grocery","displayName":"Grocery","origin":"local"}]}`
	if err := os.WriteFile(service.todoIndexPath(), []byte(index), 0600); err != nil {
		t.Fatal(err)
	}
	remote := `{"version":1,"listId":"AAMkRemoteTodo","displayName":"Family To Do",` +
		`"deltaLink":"https://graph.microsoft.com/v1.0/me/todo/lists/AAMkRemoteTodo/tasks/delta?$deltatoken=y",` +
		`"tasks":[` +
		`{"id":"AAMkTaskA","title":"Call the plumber","status":"notStarted","importance":"high","_etag":5,"dashgoAssignment":{"personId":"p1","personNameSnapshot":"Sam","assignedAt":1}},` +
		`{"id":"local-99","title":"Buy stamps","status":"notStarted","importance":"normal","_pending":"create","_etag":6},` +
		`{"id":"AAMkTaskB","title":"Return library books","status":"completed","importance":"normal","_syncFailed":true,"_cloudIgnored":true}` +
		`],"pendingOps":[{"op":"create","listId":"AAMkRemoteTodo","taskId":"local-99","payload":{"title":"Buy stamps"}},{"op":"delete","listId":"AAMkRemoteTodo","taskId":"AAMkGone","blocked":true,"lastStatus":403}],` +
		`"lastSyncAt":1765000000000,"lastError":"Microsoft asked Dash-Go to wait"}`
	if err := os.WriteFile(service.todoListPath("AAMkRemoteTodo"), []byte(remote), 0600); err != nil {
		t.Fatal(err)
	}
	grocery := `{"version":1,"listId":"local-grocery","displayName":"Grocery","tasks":[{"id":"milk","title":"Milk","status":"notStarted","importance":"normal"}]}`
	if err := os.WriteFile(service.todoListPath(LocalGroceryListID), []byte(grocery), 0600); err != nil {
		t.Fatal(err)
	}
}

func TestRetireMicrosoftSyncConvertsA200LinkedInstallToLocalLists(t *testing.T) {
	service := testTodoService(t)
	seed2_0_0MicrosoftState(t, service)
	groceryBefore, err := os.ReadFile(service.todoListPath(LocalGroceryListID))
	if err != nil {
		t.Fatal(err)
	}

	result, err := service.RetireMicrosoftSync()
	if err != nil {
		t.Fatalf("retire: %v", err)
	}
	if !result.TokenRemoved || !result.IndexRewritten || result.CachesRewritten != 1 {
		t.Fatalf("result=%#v, want the token removed, the index rewritten and exactly one cache rewritten", result)
	}
	if strings.Join(result.ListsConverted, ",") != "AAMkRemoteTodo,AAMkLegacyNoOrigin" {
		t.Fatalf("converted=%v, want the Microsoft list and the legacy origin-less one", result.ListsConverted)
	}

	// The saved Microsoft sign-in is gone.
	if _, err := os.Stat(service.legacyTokenFile); !os.IsNotExist(err) {
		t.Fatalf("token file still present: %v", err)
	}
	// Only the sync-only settings are gone; the household's choices stay.
	settings := service.Settings()
	for _, key := range retiredTodoSettingKeys {
		if _, ok := settings[key]; ok {
			t.Fatalf("settings.todo.%s survived: %#v", key, settings)
		}
	}
	if service.Map()["todo"] != "AAMkRemoteTodo" || settings["dashboardDock"] != true {
		t.Fatalf("mapping/dock choice lost: map=%v settings=%#v", service.Map(), settings)
	}

	// Every list is local and keeps its ID and name; no delta cursor remains.
	rawIndex, err := os.ReadFile(service.todoIndexPath())
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(string(rawIndex), "deltaLink") || strings.Contains(string(rawIndex), `"microsoft"`) {
		t.Fatalf("index still carries Microsoft sync state: %s", rawIndex)
	}
	for _, id := range []string{"AAMkRemoteTodo", "AAMkLegacyNoOrigin"} {
		info, ok := service.ListInfoByID(id)
		if !ok || info.Origin != ListOriginLocal {
			t.Fatalf("list %s = %#v ok=%v, want a local list", id, info, ok)
		}
	}

	// The converted cache keeps every item (including the never-sent create)
	// with its assignee, and drops all sync state.
	rawCache, err := os.ReadFile(service.todoListPath("AAMkRemoteTodo"))
	if err != nil {
		t.Fatal(err)
	}
	for _, gone := range []string{"deltaLink", "pendingOps", "lastSyncAt", "lastError", "_pending", "_syncFailed", "_cloudIgnored", "graph.microsoft.com"} {
		if strings.Contains(string(rawCache), gone) {
			t.Fatalf("converted cache still contains %q: %s", gone, rawCache)
		}
	}
	cache := service.ReadListCache("AAMkRemoteTodo")
	titles := []string{}
	for _, task := range cache.Tasks {
		titles = append(titles, task.Title+"/"+task.Status)
	}
	if strings.Join(titles, "|") != "Call the plumber/notStarted|Buy stamps/notStarted|Return library books/completed" {
		t.Fatalf("items changed: %v", titles)
	}
	if cache.Tasks[0].DashGoAssignment == nil || cache.Tasks[0].DashGoAssignment.PersonID != "p1" || cache.Tasks[1].ETag != 6 {
		t.Fatalf("assignment/etag lost: %#v", cache.Tasks)
	}
	var decoded map[string]any
	if err := json.Unmarshal(rawCache, &decoded); err != nil {
		t.Fatalf("converted cache is not JSON: %v", err)
	}

	// A cache that never carried sync state is not rewritten at all.
	groceryAfter, err := os.ReadFile(service.todoListPath(LocalGroceryListID))
	if err != nil {
		t.Fatal(err)
	}
	if string(groceryAfter) != string(groceryBefore) {
		t.Fatalf("an already-local cache was rewritten:\nbefore %s\nafter  %s", groceryBefore, groceryAfter)
	}

	// The status document no longer advertises any Microsoft state.
	status, err := json.Marshal(service.StatusPayload())
	if err != nil {
		t.Fatal(err)
	}
	for _, gone := range []string{"syncMode", "syncActive", "clientId", "account", "inboundSync", "blockedWrites", "manualListSync", "linkedAt", "accessExpiresAt", `"auth"`, "microsoft"} {
		if strings.Contains(string(status), gone) {
			t.Fatalf("status still reports %q: %s", gone, status)
		}
	}
}

func TestRetireMicrosoftSyncIsIdempotentAndQuietOnAFreshInstall(t *testing.T) {
	service := testTodoService(t)
	result, err := service.RetireMicrosoftSync()
	if err != nil || result.Changed() {
		t.Fatalf("fresh install: result=%#v err=%v, want nothing changed", result, err)
	}
	if _, err := os.Stat(service.todoIndexPath()); !os.IsNotExist(err) {
		t.Fatalf("a fresh install must not gain a list index: %v", err)
	}

	seed2_0_0MicrosoftState(t, service)
	if _, err := service.RetireMicrosoftSync(); err != nil {
		t.Fatal(err)
	}
	index, _ := os.ReadFile(service.todoIndexPath())
	cache, _ := os.ReadFile(service.todoListPath("AAMkRemoteTodo"))
	again, err := service.RetireMicrosoftSync()
	if err != nil || again.Changed() {
		t.Fatalf("second pass: result=%#v err=%v, want nothing changed", again, err)
	}
	index2, _ := os.ReadFile(service.todoIndexPath())
	cache2, _ := os.ReadFile(service.todoListPath("AAMkRemoteTodo"))
	if string(index) != string(index2) || string(cache) != string(cache2) {
		t.Fatal("a second pass rewrote already-converted files")
	}
}

func TestRetireMicrosoftSyncLeavesAnUndecodableCacheAlone(t *testing.T) {
	service := testTodoService(t)
	if err := os.MkdirAll(service.todoDir, 0700); err != nil {
		t.Fatal(err)
	}
	broken := []byte(`{"listId":"local-todo","pendingOps":[` /* truncated write */)
	path := service.todoListPath(LocalTodoListID)
	if err := os.WriteFile(path, broken, 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := service.RetireMicrosoftSync(); err != nil {
		t.Fatal(err)
	}
	after, err := os.ReadFile(filepath.Clean(path))
	if err != nil {
		t.Fatal(err)
	}
	if string(after) != string(broken) {
		t.Fatalf("an undecodable cache was replaced: %s", after)
	}
}
