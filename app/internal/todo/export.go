package todo

// Exported aliases preserve the established route and JSON contract while the
// implementation-owned types and locks remain inside this package.
type (
	ListInfo                 = todoListInfo
	ListsIndex               = todoListsIndex
	TaskAssignment           = todoTaskAssignment
	Task                     = todoTask
	ChecklistItem            = todoChecklistItem
	ListCache                = todoListCache
	DashboardDockItem        = todoDashboardDockItem
	DashboardDockSlot        = todoDashboardDockSlot
	DashboardDockSummary     = todoDashboardDockSummary
	MigrationArchive         = todoMigrationArchive
	MigrationArchiveIndex    = todoMigrationArchiveIndex
	MigrationArchiveSnapshot = todoMigrationArchiveSnapshot
	GroceryMemoryItem        = todoGroceryMemoryItem
	TaskPatchRequest         = todoTaskPatchRequest
)

const (
	StatusFile                = todoStatusFile
	LocalTodoListID           = todoLocalTodoListID
	LocalGroceryListID        = todoLocalGroceryListID
	ListOriginLocal           = todoListOriginLocal
	DashboardDockPreviewLimit = todoDashboardDockPreviewLimit
	DashboardDockPerSlotLimit = todoDashboardDockPerSlotLimit
	GroceryMemoryLimit        = todoGroceryMemoryLimit
	GroceryMemoryAliasLimit   = todoGroceryMemoryAliasLimit
	GroceryMemoryTitleRunes   = todoGroceryMemoryTitleRunes
	MigrationArchiveRetention = todoMigrationArchiveRetention
)

func NowMillis() int64 { return todoNowMillis() }

func TaskFromBody(id string, body map[string]any) Task      { return todoTaskFromBody(id, body) }
func TaskPatchRequests(raw any) ([]TaskPatchRequest, error) { return todoTaskPatchRequests(raw) }

func (a *Service) GroceryMemory() []GroceryMemoryItem { return a.todoGroceryMemory() }
func (a *Service) AddGroceryMemoryItem(title string) ([]GroceryMemoryItem, error) {
	return a.addTodoGroceryMemoryItem(title)
}
func (a *Service) EditGroceryMemoryItem(key, title string) ([]GroceryMemoryItem, error) {
	return a.editTodoGroceryMemoryItem(key, title)
}
func (a *Service) SetGroceryMemoryPinned(key string, pinned bool) ([]GroceryMemoryItem, error) {
	return a.setTodoGroceryMemoryPinned(key, pinned)
}
func (a *Service) HideGroceryMemoryItem(key string) ([]GroceryMemoryItem, error) {
	return a.hideTodoGroceryMemoryItem(key)
}
func (a *Service) RestoreGroceryMemoryItem(key string) ([]GroceryMemoryItem, error) {
	return a.restoreTodoGroceryMemoryItem(key)
}
func (a *Service) DeleteGroceryMemoryItem(key string) ([]GroceryMemoryItem, error) {
	return a.deleteTodoGroceryMemoryItem(key)
}
func (a *Service) RememberGroceryTasks(tasks []Task) { a.todoRememberGroceryTasks(tasks) }
func (a *Service) ListLock(listID string) func()     { return a.todoListLock(listID) }

func (a *Service) ArchiveIndexPath() string                { return a.todoArchiveIndexPath() }
func (a *Service) ArchiveSnapshotPath(id string) string    { return a.todoArchiveSnapshotPath(id) }
func (a *Service) ReadArchiveIndex() MigrationArchiveIndex { return a.readTodoArchiveIndex() }
func (a *Service) PurgeExpiredArchives()                   { a.todoPurgeExpiredArchives() }
func (a *Service) StartArchiveJanitor()                    { a.startTodoArchiveJanitor() }
func (a *Service) TaskAssignmentName(task Task) string     { return a.todoTaskAssignmentName(task) }

func (a *Service) AssignTaskPerson(listID, taskID, personID string) (ListCache, error) {
	return a.todoAssignTaskPerson(listID, taskID, personID)
}

func (a *Service) ListInfoByID(id string) (ListInfo, bool) { return a.todoListInfoByID(id) }
func (a *Service) Settings() map[string]any                { return a.todoSettings() }
func (a *Service) WriteSettings(mut func(map[string]any)) (map[string]any, error) {
	return a.writeTodoSettings(mut)
}
func (a *Service) DashboardDockEnabled() bool                 { return a.todoDashboardDockEnabled() }
func (a *Service) DashboardDockSlots() map[string]bool        { return a.todoDashboardDockSlots() }
func (a *Service) DashboardDockSummary() DashboardDockSummary { return a.todoDashboardDockSummary() }
func (a *Service) Map() map[string]string                     { return a.todoMap() }
func (a *Service) ListPath(id string) string                  { return a.todoListPath(id) }

func (a *Service) ReadListsIndex() ListsIndex             { return a.readTodoListsIndex() }
func (a *Service) WriteListsIndex(index ListsIndex) error { return a.writeTodoListsIndex(index) }
func (a *Service) UpsertListInfo(info ListInfo) error     { return a.todoUpsertListInfo(info) }

func (a *Service) ReadListCache(id string) ListCache    { return a.readTodoListCache(id) }
func (a *Service) WriteListCache(cache ListCache) error { return a.writeTodoListCache(cache) }

func (a *Service) StatusPayload() map[string]any { return a.todoStatusPayload() }
func (a *Service) UpsertTask(listID string, body map[string]any) (ListCache, error) {
	return a.upsertTodoTask(listID, body)
}
func (a *Service) PatchTask(listID, taskID string, body map[string]any) (ListCache, error) {
	return a.patchTodoTask(listID, taskID, body)
}
func (a *Service) DeleteTask(listID, taskID string) (ListCache, error) {
	return a.deleteTodoTask(listID, taskID)
}
func (a *Service) ClearCompletedSnapshot(listID string, ids []string) (ListCache, int, error) {
	return a.clearTodoCompletedSnapshot(listID, ids)
}
func (a *Service) PatchTasksBatch(listID string, requests []TaskPatchRequest) (ListCache, int, error) {
	return a.patchTodoTasksBatch(listID, requests)
}
