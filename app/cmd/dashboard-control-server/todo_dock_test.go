package main

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestTodoDashboardDockDefaultsSelectBothPermanentLists(t *testing.T) {
	a := newTodoTestApp(t)
	slots := a.todoDashboardDockSlots()
	if !slots["todo"] || !slots["grocery"] {
		t.Fatalf("legacy/missing dock slots = %#v, want both permanent defaults", slots)
	}
	if a.todoDashboardDockEnabled() {
		t.Fatal("Bottom Lists dock must remain default-off even though both source lists are selected")
	}
	if _, err := a.writeTodoSettings(func(todo map[string]any) { todo["dashboardDock"] = true }); err != nil {
		t.Fatal(err)
	}
	status := a.todoStatusPayload()
	statusSlots, ok := status["dashboardDockSlots"].(map[string]bool)
	if !ok || !statusSlots["todo"] || !statusSlots["grocery"] {
		t.Fatalf("status dock slots = %#v, want both selected", status["dashboardDockSlots"])
	}
}

func TestTodoDashboardDockSummaryIsBoundedAndDeduplicatesSharedMappings(t *testing.T) {
	a := newTodoTestApp(t)
	if _, err := a.writeTodoSettings(func(todo map[string]any) {
		todo["dashboardDock"] = true
		todo["dashboardDockSlots"] = map[string]any{"todo": true, "grocery": true}
		todo["map"] = map[string]any{"todo": todoLocalTodoListID, "grocery": todoLocalTodoListID}
	}); err != nil {
		t.Fatal(err)
	}
	for range todoDashboardDockPreviewLimit + 3 {
		if _, err := a.upsertTodoTask(todoLocalTodoListID, map[string]any{"title": "  Grocery\nitem  "}); err != nil {
			t.Fatal(err)
		}
	}
	summary := a.todoDashboardDockSummary()
	if !summary.Enabled || summary.TotalOpenCount != todoDashboardDockPreviewLimit+3 {
		t.Fatalf("summary = %#v, want enabled with every open item counted once", summary)
	}
	if len(summary.Slots) != 1 || summary.Slots[0].Slot != "todo" {
		t.Fatalf("shared list mapping must appear once in stable slot order: %#v", summary.Slots)
	}
	if len(summary.Slots[0].Items) > todoDashboardDockPerSlotLimit || len(summary.Slots[0].Items) > todoDashboardDockPreviewLimit {
		t.Fatalf("dock preview was not bounded: %#v", summary.Slots[0].Items)
	}
	if got := summary.Slots[0].Items[0].Title; got != "Grocery item" {
		t.Fatalf("dock preview text = %q, want normalized bounded title", got)
	}
}

func TestTodoDashboardDockSlotEndpointKeepsOneSelectedList(t *testing.T) {
	a := newTodoTestApp(t)
	request := func(body map[string]any) *httptest.ResponseRecorder {
		w := httptest.NewRecorder()
		r := httptest.NewRequest(http.MethodPost, "/api/todo/dock/slots", nil)
		r.Header.Set("X-Dashboard-Token", a.issueToken())
		if !a.handleTodoPost(w, r, "/api/todo/dock/slots", body) {
			t.Fatal("dashboard dock slot endpoint was not handled")
		}
		return w
	}

	w := request(map[string]any{"slots": map[string]any{"grocery": false}})
	if w.Code != http.StatusOK {
		t.Fatalf("hide Grocery returned %d: %s", w.Code, w.Body.String())
	}
	var payload map[string]any
	if err := json.Unmarshal(w.Body.Bytes(), &payload); err != nil {
		t.Fatal(err)
	}
	slots, ok := payload["dashboardDockSlots"].(map[string]any)
	if !ok || slots["todo"] != true || slots["grocery"] != false {
		t.Fatalf("slot selection payload = %#v", payload["dashboardDockSlots"])
	}

	w = request(map[string]any{"slots": map[string]any{"todo": false}})
	if w.Code != http.StatusBadRequest {
		t.Fatalf("last selected list returned %d, want 400: %s", w.Code, w.Body.String())
	}
	persisted := a.todoDashboardDockSlots()
	if !persisted["todo"] || persisted["grocery"] {
		t.Fatalf("failed final-slot removal changed persisted selection: %#v", persisted)
	}
}

func TestTodoDashboardDockEndpointReturnsCacheOnlySummary(t *testing.T) {
	a := newTodoTestApp(t)
	if _, err := a.writeTodoSettings(func(todo map[string]any) { todo["dashboardDock"] = true }); err != nil {
		t.Fatal(err)
	}
	if _, err := a.upsertTodoTask(todoLocalGroceryListID, map[string]any{"title": "Milk"}); err != nil {
		t.Fatal(err)
	}
	w := httptest.NewRecorder()
	r := httptest.NewRequest(http.MethodGet, "/api/todo/dock", nil)
	if !a.handleTodoGet(w, r, "/api/todo/dock") {
		t.Fatal("dashboard dock summary route was not handled")
	}
	if w.Code != http.StatusOK {
		t.Fatalf("dashboard dock summary returned %d: %s", w.Code, w.Body.String())
	}
	var summary todoDashboardDockSummary
	if err := json.Unmarshal(w.Body.Bytes(), &summary); err != nil {
		t.Fatalf("dock summary returned invalid JSON: %v", err)
	}
	if summary.TotalOpenCount != 1 || len(summary.Slots) != 2 {
		t.Fatalf("dock summary = %#v, want cache-only selected list summaries", summary)
	}
}

// Q40 (D35) evidence gate: the dock ticker's summary is fed by the DEVICE-LOCAL lists, not
// by Microsoft To Do sync. A fresh device has no token file (todoCloudSyncEnabled false, and
// no list is cloud-syncable), yet the default dock slots map to the permanent local lists
// "local-todo"/"local-grocery" (todoDefaultMap, todo_store.go:30) which the list index always
// keeps (mergeTodoDefaultLists, todo_store.go:261). Open items written through the local task
// endpoint must therefore appear in the dock summary slots — the surface the 1.5.26 ticker
// consumes via GET /api/todo/dock (lists-dock.js:146-150) — so the ticker keeps working after
// D31 removes Microsoft To Do entirely.
func TestTodoDashboardDockSummaryFeedsFromDeviceLocalListsWithoutMicrosoft(t *testing.T) {
	a := newTodoTestApp(t)
	if a.todoCloudSyncEnabled() {
		t.Fatal("fresh test device must not have Microsoft cloud sync enabled")
	}
	if a.todoListCloudSyncEnabled(todoLocalTodoListID) || a.todoListCloudSyncEnabled(todoLocalGroceryListID) {
		t.Fatal("the permanent local lists must not be cloud-syncable on a device-local install")
	}
	if _, err := a.writeTodoSettings(func(todo map[string]any) { todo["dashboardDock"] = true }); err != nil {
		t.Fatal(err)
	}
	for _, spec := range []struct{ list, title string }{
		{todoLocalTodoListID, "Take the recycling out"},
		{todoLocalGroceryListID, "Oat milk"},
		{todoLocalGroceryListID, "Dish soap"},
	} {
		if _, err := a.upsertTodoTask(spec.list, map[string]any{"title": spec.title}); err != nil {
			t.Fatal(err)
		}
	}

	summary := a.todoDashboardDockSummary()
	byList := map[string]todoDashboardDockSlot{}
	for _, slot := range summary.Slots {
		byList[slot.ListID] = slot
	}
	if summary.TotalOpenCount != 3 || len(summary.Slots) != 2 {
		t.Fatalf("dock summary without Microsoft = %#v, want both device-local lists with every open item counted", summary)
	}
	todoSlot, ok := byList[todoLocalTodoListID]
	if !ok || todoSlot.Slot != "todo" || todoSlot.Title != "To Do" || todoSlot.OpenCount != 1 || len(todoSlot.Items) != 1 || todoSlot.Items[0].Title != "Take the recycling out" {
		t.Fatalf("local To Do list missing from dock summary slots: %#v", summary.Slots)
	}
	grocerySlot, ok := byList[todoLocalGroceryListID]
	if !ok || grocerySlot.Slot != "grocery" || grocerySlot.Title != "Grocery" || grocerySlot.OpenCount != 2 || len(grocerySlot.Items) != 2 {
		t.Fatalf("local Grocery list missing from dock summary slots: %#v", summary.Slots)
	}

	// The same payload the web ticker fetches must carry the local slots.
	w := httptest.NewRecorder()
	r := httptest.NewRequest(http.MethodGet, "/api/todo/dock", nil)
	if !a.handleTodoGet(w, r, "/api/todo/dock") {
		t.Fatal("dashboard dock summary route was not handled")
	}
	if w.Code != http.StatusOK {
		t.Fatalf("dashboard dock summary returned %d: %s", w.Code, w.Body.String())
	}
	var wire todoDashboardDockSummary
	if err := json.Unmarshal(w.Body.Bytes(), &wire); err != nil {
		t.Fatalf("dock summary wire payload invalid: %v", err)
	}
	if wire.TotalOpenCount != 3 || len(wire.Slots) != 2 {
		t.Fatalf("ticker-visible dock summary = %#v, want the device-local slots with open counts 1+2", wire)
	}
	for _, slot := range wire.Slots {
		if slot.ListID != todoLocalTodoListID && slot.ListID != todoLocalGroceryListID {
			t.Fatalf("dock summary slot %q is not a device-local list", slot.ListID)
		}
	}
}
