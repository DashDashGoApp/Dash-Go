package settings

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// config.local.js carries the household's theme plus every local default the
// installer seeded. The write must replace the file atomically: a truncated
// script left behind by a power cut is an unreadable config, not a stale one.
func TestWriteThemeReplacesConfigLocalAtomically(t *testing.T) {
	service := testService(t)
	path := service.ConfigLocal()
	if err := os.MkdirAll(filepath.Dir(path), 0755); err != nil {
		t.Fatal(err)
	}
	original := "window.DASHBOARD_LOCAL = { weatherProvider: \"nws\" };\n"
	if err := os.WriteFile(path, []byte(original), 0644); err != nil {
		t.Fatal(err)
	}
	before, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}

	if err := service.WriteTheme("paper"); err != nil {
		t.Fatal(err)
	}

	after, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if os.SameFile(before, after) {
		t.Fatal("config.local.js was rewritten in place; the write is not atomic")
	}
	body, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(body), `theme: "paper"`) {
		t.Fatalf("theme not updated: %q", body)
	}
	if !strings.Contains(string(body), "weatherProvider") {
		t.Fatalf("unrelated local defaults were lost: %q", body)
	}
	residue, err := filepath.Glob(filepath.Join(filepath.Dir(path), ".tmp-*"))
	if err != nil {
		t.Fatal(err)
	}
	if len(residue) != 0 {
		t.Fatalf("temporary files left behind: %v", residue)
	}
}

// The first-write branch (no config.local.js yet) must also land a complete
// file, creating the config directory when the installer has not made it.
func TestWriteThemeCreatesConfigLocalWithoutExistingFile(t *testing.T) {
	service := testService(t)
	path := service.ConfigLocal()
	if err := os.RemoveAll(filepath.Dir(path)); err != nil {
		t.Fatal(err)
	}
	if err := service.WriteTheme("paper"); err != nil {
		t.Fatal(err)
	}
	body, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("config.local.js was not created: %v", err)
	}
	if got, want := strings.TrimSpace(string(body)), `window.DASHBOARD_LOCAL = { theme: "paper" };`; got != want {
		t.Fatalf("config.local.js = %q; want %q", got, want)
	}
}
