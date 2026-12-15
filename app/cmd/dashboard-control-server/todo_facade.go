package main

import (
	"log"
	"time"

	todopkg "github.com/DashDashGoApp/Dash-Go/app/internal/todo"
)

// Lists route and cross-domain adapters stay in package main. The
// internal/todo service owns all durable To Do/Grocery state and locks.
type (
	todoListInfo                 = todopkg.ListInfo
	todoListsIndex               = todopkg.ListsIndex
	todoTaskAssignment           = todopkg.TaskAssignment
	todoTask                     = todopkg.Task
	todoChecklistItem            = todopkg.ChecklistItem
	todoListCache                = todopkg.ListCache
	todoDashboardDockItem        = todopkg.DashboardDockItem
	todoDashboardDockSlot        = todopkg.DashboardDockSlot
	todoDashboardDockSummary     = todopkg.DashboardDockSummary
	todoMigrationArchive         = todopkg.MigrationArchive
	todoMigrationArchiveIndex    = todopkg.MigrationArchiveIndex
	todoMigrationArchiveSnapshot = todopkg.MigrationArchiveSnapshot
	todoGroceryMemoryItem        = todopkg.GroceryMemoryItem
	todoTaskPatchRequest         = todopkg.TaskPatchRequest
)

const (
	todoStatusFile                = todopkg.StatusFile
	todoLocalTodoListID           = todopkg.LocalTodoListID
	todoLocalGroceryListID        = todopkg.LocalGroceryListID
	todoListOriginLocal           = todopkg.ListOriginLocal
	todoDashboardDockPreviewLimit = todopkg.DashboardDockPreviewLimit
	todoDashboardDockPerSlotLimit = todopkg.DashboardDockPerSlotLimit
	todoGroceryMemoryLimit        = todopkg.GroceryMemoryLimit
	todoGroceryMemoryAliasLimit   = todopkg.GroceryMemoryAliasLimit
	todoGroceryMemoryTitleRunes   = todopkg.GroceryMemoryTitleRunes
	todoMigrationArchiveRetention = todopkg.MigrationArchiveRetention
)

func (a *app) todoService() *todopkg.Service {
	a.todoInitMu.Lock()
	defer a.todoInitMu.Unlock()
	if a.todo == nil {
		a.todo = todopkg.New(todopkg.ServiceConfig{
			TodoDir:          a.todoDir,
			LegacyTokenFile:  a.todoLegacyTokenFile,
			LoadSettings:     a.loadSettings,
			UpdateSettings:   a.updateSettings,
			MutateSettings:   a.mutateSettings,
			PeoplePayload:    a.householdPeoplePayload,
			AssignmentLookup: a.householdPeopleAssignmentLookup,
			ActiveAssignment: a.householdPeopleActiveAssignment,
			PersonName:       householdPersonAssignmentName,
			Emit:             a.todoEmit,
			Now:              time.Now,
		})
	}
	return a.todo
}

// retireTodoMicrosoftSync runs once at server start (2.0.1): it deletes the
// saved Microsoft sign-in and turns Microsoft-synced lists into local lists.
// A failure is logged and retried on the next start; local lists keep working.
func (a *app) retireTodoMicrosoftSync() {
	if _, err := a.todoService().RetireMicrosoftSync(); err != nil {
		log.Printf("todo: could not fully retire Microsoft To Do sync (will retry next start): %v", err)
	}
}

// Pure contract adapters keep existing main-package route and integration
// tests stable while the implementations live with the service.
func todoNowMillis() int64                                     { return todopkg.NowMillis() }
func todoTaskFromBody(id string, body map[string]any) todoTask { return todopkg.TaskFromBody(id, body) }
func todoTaskPatchRequests(raw any) ([]todoTaskPatchRequest, error) {
	return todopkg.TaskPatchRequests(raw)
}

func (a *app) todoGroceryMemory() []todoGroceryMemoryItem { return a.todoService().GroceryMemory() }
func (a *app) addTodoGroceryMemoryItem(title string) ([]todoGroceryMemoryItem, error) {
	return a.todoService().AddGroceryMemoryItem(title)
}
func (a *app) editTodoGroceryMemoryItem(key, title string) ([]todoGroceryMemoryItem, error) {
	return a.todoService().EditGroceryMemoryItem(key, title)
}
func (a *app) setTodoGroceryMemoryPinned(key string, pinned bool) ([]todoGroceryMemoryItem, error) {
	return a.todoService().SetGroceryMemoryPinned(key, pinned)
}
func (a *app) hideTodoGroceryMemoryItem(key string) ([]todoGroceryMemoryItem, error) {
	return a.todoService().HideGroceryMemoryItem(key)
}
func (a *app) restoreTodoGroceryMemoryItem(key string) ([]todoGroceryMemoryItem, error) {
	return a.todoService().RestoreGroceryMemoryItem(key)
}
func (a *app) deleteTodoGroceryMemoryItem(key string) ([]todoGroceryMemoryItem, error) {
	return a.todoService().DeleteGroceryMemoryItem(key)
}
func (a *app) todoRememberGroceryTasks(tasks []todoTask) { a.todoService().RememberGroceryTasks(tasks) }
func (a *app) todoListLock(listID string) func()         { return a.todoService().ListLock(listID) }

func (a *app) todoArchiveIndexPath() string { return a.todoService().ArchiveIndexPath() }
func (a *app) todoArchiveSnapshotPath(id string) string {
	return a.todoService().ArchiveSnapshotPath(id)
}
func (a *app) readTodoArchiveIndex() todoMigrationArchiveIndex {
	return a.todoService().ReadArchiveIndex()
}
func (a *app) todoPurgeExpiredArchives() { a.todoService().PurgeExpiredArchives() }
func (a *app) startTodoArchiveJanitor()  { a.todoService().StartArchiveJanitor() }
func (a *app) todoTaskAssignmentName(task todoTask) string {
	return a.todoService().TaskAssignmentName(task)
}

func (a *app) todoAssignTaskPerson(listID, taskID, personID string) (todoListCache, error) {
	return a.todoService().AssignTaskPerson(listID, taskID, personID)
}

func (a *app) todoListInfoByID(id string) (todoListInfo, bool) {
	return a.todoService().ListInfoByID(id)
}
func (a *app) todoSettings() map[string]any { return a.todoService().Settings() }
func (a *app) writeTodoSettings(mut func(map[string]any)) (map[string]any, error) {
	return a.todoService().WriteSettings(mut)
}
func (a *app) todoDashboardDockEnabled() bool          { return a.todoService().DashboardDockEnabled() }
func (a *app) todoDashboardDockSlots() map[string]bool { return a.todoService().DashboardDockSlots() }

func (a *app) todoDashboardDockSummary() todoDashboardDockSummary {
	return a.todoService().DashboardDockSummary()
}

func (a *app) todoMap() map[string]string { return a.todoService().Map() }

func (a *app) todoListPath(id string) string { return a.todoService().ListPath(id) }

func (a *app) readTodoListsIndex() todoListsIndex { return a.todoService().ReadListsIndex() }
func (a *app) writeTodoListsIndex(index todoListsIndex) error {
	return a.todoService().WriteListsIndex(index)
}
func (a *app) todoUpsertListInfo(info todoListInfo) error {
	return a.todoService().UpsertListInfo(info)
}

func (a *app) readTodoListCache(id string) todoListCache { return a.todoService().ReadListCache(id) }
func (a *app) writeTodoListCache(cache todoListCache) error {
	return a.todoService().WriteListCache(cache)
}

func (a *app) todoStatusPayload() map[string]any { return a.todoService().StatusPayload() }
func (a *app) upsertTodoTask(listID string, body map[string]any) (todoListCache, error) {
	return a.todoService().UpsertTask(listID, body)
}
func (a *app) patchTodoTask(listID, taskID string, body map[string]any) (todoListCache, error) {
	return a.todoService().PatchTask(listID, taskID, body)
}
func (a *app) deleteTodoTask(listID, taskID string) (todoListCache, error) {
	return a.todoService().DeleteTask(listID, taskID)
}
func (a *app) clearTodoCompletedSnapshot(listID string, ids []string) (todoListCache, int, error) {
	return a.todoService().ClearCompletedSnapshot(listID, ids)
}
func (a *app) patchTodoTasksBatch(listID string, req []todoTaskPatchRequest) (todoListCache, int, error) {
	return a.todoService().PatchTasksBatch(listID, req)
}
