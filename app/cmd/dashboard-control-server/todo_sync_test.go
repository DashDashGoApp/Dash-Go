package main

import (
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"
)

func newTodoTestApp(t *testing.T) *app {
	t.Helper()
	dir := t.TempDir()
	a := &app{
		dash:                dir,
		home:                dir,
		configDir:           filepath.Join(dir, "config"),
		cacheDir:            filepath.Join(dir, "cache"),
		logDir:              filepath.Join(dir, "logs"),
		todoDir:             filepath.Join(dir, "config", "todo"),
		todoLegacyTokenFile: filepath.Join(dir, ".dashboard-todo.json"),
		settingsFile:        filepath.Join(dir, "config", "settings.json"),
		todoStreams:         map[chan []byte]bool{},
	}
	a.ensureDirs()
	return a
}

func TestTodoOpaqueListIDsUseHashedCacheFiles(t *testing.T) {
	a := newTodoTestApp(t)
	path := a.todoListPath("graph/list/id/with/slashes")
	if filepath.Dir(path) != a.todoDir {
		t.Fatalf("todo cache escaped directory: %s", path)
	}
	if filepath.Base(path) == "graph/list/id/with/slashes.json" {
		t.Fatalf("opaque graph id was used directly as filename")
	}
}

func TestTodoLocalDefaultsRemainAvailableWithoutSettings(t *testing.T) {
	a := newTodoTestApp(t)
	status := a.todoStatusPayload()
	if got := status["source"]; got != todoListOriginLocal {
		t.Fatalf("default source = %#v, want local", got)
	}
	mapping, _ := status["map"].(map[string]string)
	if mapping["todo"] != todoLocalTodoListID || mapping["grocery"] != todoLocalGroceryListID {
		t.Fatalf("local default mapping = %#v", mapping)
	}
	if _, err := os.Stat(a.settingsFile); !os.IsNotExist(err) {
		t.Fatalf("status read should not seed settings: %v", err)
	}

	cache, err := a.upsertTodoTask(todoLocalTodoListID, map[string]any{"title": "Milk"})
	if err != nil {
		t.Fatal(err)
	}
	if len(cache.Tasks) != 1 || cache.Tasks[0].Title != "Milk" {
		t.Fatalf("unexpected local task cache: %#v", cache.Tasks)
	}
	cache, err = a.patchTodoTask(todoLocalTodoListID, cache.Tasks[0].ID, map[string]any{"status": "completed"})
	if err != nil {
		t.Fatal(err)
	}
	if cache.Tasks[0].Status != "completed" {
		t.Fatalf("local-only patch must stay local: %#v", cache)
	}
}

func TestTodoLegacyVisibilityDoesNotHidePermanentMappings(t *testing.T) {
	a := newTodoTestApp(t)
	if _, err := a.writeTodoSettings(func(todo map[string]any) {
		todo["enabled"] = false // beta.36 legacy state must be ignored by beta.37.
		todo["map"] = map[string]any{"todo": "", "grocery": ""}
	}); err != nil {
		t.Fatal(err)
	}
	status := a.todoStatusPayload()
	mapping, _ := status["map"].(map[string]string)
	if mapping["todo"] != todoLocalTodoListID || mapping["grocery"] != todoLocalGroceryListID {
		t.Fatalf("legacy visibility/empty mappings hid permanent slots: %#v", mapping)
	}
	w := httptest.NewRecorder()
	r := httptest.NewRequest(http.MethodPost, "/api/todo/apps", nil)
	if !a.handleTodoPost(w, r, "/api/todo/apps", map[string]any{"enabled": false}) {
		t.Fatal("retired Todo endpoint was not rejected by the Todo router")
	}
	if w.Code != http.StatusNotFound {
		t.Fatalf("retired apps visibility route returned %d, want 404: %s", w.Code, w.Body.String())
	}
	status = a.todoStatusPayload()
	mapping, _ = status["map"].(map[string]string)
	if mapping["todo"] != todoLocalTodoListID || mapping["grocery"] != todoLocalGroceryListID {
		t.Fatalf("retired route changed permanent mappings: %#v", mapping)
	}
}

func TestTodoDashboardDockDefaultsOffAndPersistsIndependentlyOfPermanentApps(t *testing.T) {
	a := newTodoTestApp(t)
	if a.todoDashboardDockEnabled() {
		t.Fatal("dashboard Lists dock must default off")
	}
	if _, err := a.writeTodoSettings(func(todo map[string]any) {
		todo["dashboardDock"] = true
	}); err != nil {
		t.Fatal(err)
	}
	if !a.todoDashboardDockEnabled() {
		t.Fatal("persisted dashboard Lists dock was not enabled")
	}
	status := a.todoStatusPayload()
	if dock, _ := status["dashboardDock"].(bool); !dock {
		t.Fatalf("status omitted persisted dashboard dock state: %#v", status)
	}
	if _, exists := status["enabled"]; exists {
		t.Fatalf("dashboard dock status must not expose retired app visibility: %#v", status)
	}
	dockMap, _ := status["dockMap"].(map[string]string)
	if dockMap["todo"] != todoLocalTodoListID || dockMap["grocery"] != todoLocalGroceryListID {
		t.Fatalf("dashboard dock must retain local defaults independently of permanent Apps tiles: %#v", dockMap)
	}
}
