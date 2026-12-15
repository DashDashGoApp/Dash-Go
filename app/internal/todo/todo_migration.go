package todo

import (
	"encoding/json"
	"os"
	"path/filepath"
	"time"

	"github.com/DashDashGoApp/Dash-Go/app/internal/fileio"
)

// Archives are read-only snapshots that a pre-2.0.1 list migration left
// behind. 2.0.1 creates none; it keeps showing the existing ones and purges
// each 90 days after it was taken.
const todoMigrationArchiveRetention = 90 * 24 * time.Hour

func (a *Service) todoArchiveDir() string { return filepath.Join(a.todoDir, "archives") }
func (a *Service) todoArchiveIndexPath() string {
	return filepath.Join(a.todoArchiveDir(), "_archives.json")
}
func (a *Service) todoArchiveSnapshotPath(id string) string {
	return filepath.Join(a.todoArchiveDir(), todoSanitizedID(id)+".json")
}

func (a *Service) readTodoArchiveIndexLocked() todoMigrationArchiveIndex {
	out := todoMigrationArchiveIndex{Version: 1, Items: []todoMigrationArchive{}}
	if b, err := os.ReadFile(a.todoArchiveIndexPath()); err == nil {
		_ = json.Unmarshal(b, &out)
	}
	if out.Version == 0 {
		out.Version = 1
	}
	if out.Items == nil {
		out.Items = []todoMigrationArchive{}
	}
	return out
}

func (a *Service) readTodoArchiveIndex() todoMigrationArchiveIndex {
	a.todoArchiveMu.Lock()
	defer a.todoArchiveMu.Unlock()
	return a.readTodoArchiveIndexLocked()
}

func (a *Service) todoArchivedSourceIDs() map[string]bool {
	idx := a.readTodoArchiveIndex()
	out := map[string]bool{}
	for _, item := range idx.Items {
		// The snapshot expires after 90 days, but the archive permanently
		// retired its source list from Dash-Go mappings. This prevents an
		// archived built-in default from quietly returning after the
		// safety-retention window closes.
		if item.Source.ID != "" {
			out[item.Source.ID] = true
		}
	}
	return out
}

func (a *Service) todoArchiveStatus() []todoMigrationArchive {
	idx := a.readTodoArchiveIndex()
	now := todoNowMillis()
	out := make([]todoMigrationArchive, 0, len(idx.Items))
	for _, item := range idx.Items {
		if item.ExpiresAt > now {
			out = append(out, item)
		}
	}
	return out
}

func (a *Service) todoPurgeExpiredArchives() {
	now := todoNowMillis()
	a.todoArchiveMu.Lock()
	idx := a.readTodoArchiveIndexLocked()
	expired := make([]todoMigrationArchive, 0)
	changed := false
	for i := range idx.Items {
		item := &idx.Items[i]
		if item.PurgedAt == 0 && item.ExpiresAt > 0 && item.ExpiresAt <= now {
			item.PurgedAt = now
			expired = append(expired, *item)
			changed = true
		}
	}
	if changed {
		_ = fileio.WriteJSON(a.todoArchiveIndexPath(), idx)
	}
	a.todoArchiveMu.Unlock()
	for _, item := range expired {
		_ = os.Remove(a.todoArchiveSnapshotPath(item.ID))
		a.todoEmit(map[string]any{"type": "archive.purged", "archiveId": item.ID})
	}
}

func (a *Service) startTodoArchiveJanitor() {
	a.todoPurgeExpiredArchives()
	go func() {
		ticker := time.NewTicker(12 * time.Hour)
		defer ticker.Stop()
		for range ticker.C {
			a.todoPurgeExpiredArchives()
		}
	}()
}
