package events

import (
	"os"
	"path/filepath"
	"testing"
)

func TestCalendarSourcesResolveFromConfiguredCalendarDirectory(t *testing.T) {
	root := t.TempDir()
	service := New(ServiceConfig{
		DashDir:     filepath.Join(root, "immutable-app"),
		CalendarDir: filepath.Join(root, "scenario", "calendars"),
	})
	want := filepath.Join(service.CalendarDir(), "family.green.ics")
	if got := service.eventURLToPath("calendars/family.green.ics"); got != want {
		t.Fatalf("calendar source = %q, want %q", got, want)
	}
	if got := service.eventURLToPath("calendars/../outside.ics"); got != "" {
		t.Fatalf("calendar traversal escaped configured calendar directory: %q", got)
	}
	if got := service.eventURLToPath("ui/example.ics"); got != filepath.Join(root, "immutable-app", "ui", "example.ics") {
		t.Fatalf("immutable asset source = %q", got)
	}
}

// Setup through 2.1.0 wrote "#RRGGBB" colors into calendar file names.
func TestHashColorInFileNameIsNotAFragment(t *testing.T) {
	root := t.TempDir()
	service := New(ServiceConfig{DashDir: root, CalendarDir: filepath.Join(root, "calendars")})
	if err := os.MkdirAll(service.CalendarDir(), 0o755); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"pc_1.#2986CC.ics", "family.green.ics"} {
		if err := os.WriteFile(filepath.Join(service.CalendarDir(), name), nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.WriteFile(filepath.Join(filepath.Dir(root), "x#y.ics"), nil, 0o644); err != nil {
		t.Fatal(err)
	}
	for url, want := range map[string]string{
		"calendars/pc_1.#2986CC.ics":    filepath.Join(service.CalendarDir(), "pc_1.#2986CC.ics"),
		"calendars/family.green.ics#v2": filepath.Join(service.CalendarDir(), "family.green.ics"),
		"calendars/../../x#y.ics":       "",
	} {
		if got := service.eventURLToPath(url); got != want {
			t.Errorf("%s = %q, want %q", url, got, want)
		}
	}
}
