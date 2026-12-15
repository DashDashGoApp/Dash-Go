package todo

import "time"

const (
	todoStatusFile                = "_lists.json"
	todoLocalTodoListID           = "local-todo"
	todoLocalGroceryListID        = "local-grocery"
	todoListOriginLocal           = "local"
	todoDashboardDockPreviewLimit = 12
	todoDashboardDockPerSlotLimit = 8
)

type todoListInfo struct {
	ID            string `json:"id"`
	DisplayName   string `json:"displayName"`
	Origin        string `json:"origin,omitempty"`
	WellknownName string `json:"wellknownName,omitempty"`
}

type todoListsIndex struct {
	Lists     []todoListInfo `json:"lists"`
	UpdatedAt int64          `json:"updatedAt,omitempty"`
}

type todoTaskAssignment struct {
	PersonID           string `json:"personId"`
	PersonNameSnapshot string `json:"personNameSnapshot"`
	AssignedAt         int64  `json:"assignedAt"`
}

// todoDateTimeTimeZone and todoItemBody keep the established task JSON shape
// typed, so JSON-v2 behavior is deterministic and cache fingerprints never
// depend on map iteration or unknown keys.
type todoDateTimeTimeZone struct {
	DateTime string `json:"dateTime,omitempty"`
	TimeZone string `json:"timeZone,omitempty"`
}

type todoItemBody struct {
	Content     string `json:"content,omitempty"`
	ContentType string `json:"contentType,omitempty"`
}

type todoTask struct {
	ID                   string                `json:"id"`
	Title                string                `json:"title"`
	Status               string                `json:"status"`
	Importance           string                `json:"importance,omitempty"`
	DueDateTime          *todoDateTimeTimeZone `json:"dueDateTime,omitempty"`
	Body                 *todoItemBody         `json:"body,omitempty"`
	ChecklistItems       []todoChecklistItem   `json:"checklistItems,omitempty"`
	LastModifiedDateTime string                `json:"lastModifiedDateTime,omitempty"`
	ETag                 int64                 `json:"_etag,omitzero"`
	DashGoAssignment     *todoTaskAssignment   `json:"dashgoAssignment,omitempty"`
}

type todoChecklistItem struct {
	ID          string `json:"id"`
	DisplayName string `json:"displayName"`
	IsChecked   bool   `json:"isChecked"`
}

type todoListCache struct {
	Version     int        `json:"version"`
	ListID      string     `json:"listId"`
	DisplayName string     `json:"displayName"`
	Tasks       []todoTask `json:"tasks"`
}

// todoDashboardDockSummary is a bounded local-cache view for the optional
// dashboard ticker. It never performs a provider refresh or changes list state.
type todoDashboardDockItem struct {
	ID       string `json:"id"`
	Title    string `json:"title"`
	Status   string `json:"status"`
	Assignee string `json:"assignee,omitempty"`
}

type todoDashboardDockSlot struct {
	Slot      string                  `json:"slot"`
	ListID    string                  `json:"listId"`
	Title     string                  `json:"title"`
	OpenCount int                     `json:"openCount"`
	Items     []todoDashboardDockItem `json:"items"`
}

type todoDashboardDockSummary struct {
	Enabled        bool                    `json:"enabled"`
	Slots          []todoDashboardDockSlot `json:"slots"`
	TotalOpenCount int                     `json:"totalOpenCount"`
}

type todoMigrationArchive struct {
	ID         string       `json:"id"`
	Source     todoListInfo `json:"source"`
	Reason     string       `json:"reason"`
	TaskCount  int          `json:"taskCount"`
	ArchivedAt int64        `json:"archivedAt"`
	ExpiresAt  int64        `json:"expiresAt"`
	PurgedAt   int64        `json:"purgedAt,omitempty"`
}

type todoMigrationArchiveIndex struct {
	Version int                    `json:"version"`
	Items   []todoMigrationArchive `json:"items"`
}

type todoMigrationArchiveSnapshot struct {
	Version int                  `json:"version"`
	Archive todoMigrationArchive `json:"archive"`
	Cache   todoListCache        `json:"cache"`
}

func todoNowMillis() int64 { return time.Now().UnixMilli() }
