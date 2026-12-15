package settings

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestRuntimeTierForModel(t *testing.T) {
	cases := map[string]string{
		"Raspberry Pi Zero 2 W Rev 1.0":  "lite",
		"Raspberry Pi Zero W Rev 1.1":    "lite",
		"Raspberry Pi 5 Model B Rev 1.0": "balanced",
		"Raspberry Pi 3 Model B Plus":    "balanced",
		"":                               "balanced",
	}
	for model, want := range cases {
		if got := RuntimeTierForModel(model); got != want {
			t.Fatalf("tier for %q = %q, want %q", model, got, want)
		}
	}
}

func TestRuntimeTierUsesEnvSeamBeforeDeviceTree(t *testing.T) {
	t.Setenv("DASHGO_DEVICE_MODEL", "Raspberry Pi Zero 2 W Rev 1.0")
	if got := RuntimeTier(); got != "lite" {
		t.Fatalf("env seam tier=%q, want lite", got)
	}
	t.Setenv("DASHGO_DEVICE_MODEL", "")
	if got := RuntimeTier(); got != "balanced" {
		t.Fatalf("empty seam tier=%q, want balanced", got)
	}
}

// config.local.js is the file the web fallback and the kiosk shells read
// themselves, so the derived tier must land there and never drift.
func TestSyncConfigLocalTierReplacesAndInserts(t *testing.T) {
	for name, body := range map[string]string{
		"existing":  "window.DASHBOARD_LOCAL = {\n  theme: \"paper\",\n  profile: \"enhanced\",\n};\n",
		"absent":    "window.DASHBOARD_LOCAL = {\n  theme: \"paper\",\n};\n",
		"emptyfile": "window.DASHBOARD_LOCAL = {};\n",
		"inline":    "window.DASHBOARD_LOCAL = {profile:\"zero2\",theme:\"paper\"};\n",
		"decoy":     "window.DASHBOARD_LOCAL = {\n  layoutProfile: \"auto\",\n  data-profile: \"x\",\n};\n",
	} {
		t.Run(name, func(t *testing.T) {
			service := testService(t)
			if err := os.MkdirAll(filepath.Dir(service.ConfigLocal()), 0755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(service.ConfigLocal(), []byte(body), 0644); err != nil {
				t.Fatal(err)
			}
			service.syncConfigLocalTier("lite")
			got, err := os.ReadFile(service.ConfigLocal())
			if err != nil {
				t.Fatal(err)
			}
			if !strings.Contains(string(got), `profile: "lite"`) {
				t.Fatalf("derived tier missing from config.local.js: %s", got)
			}
			for _, stale := range []string{`"enhanced"`, `"zero2"`} {
				if strings.Contains(string(got), stale) {
					t.Fatalf("stale tier %s survived: %s", stale, got)
				}
			}
			if name == "decoy" {
				if !strings.Contains(string(got), `layoutProfile: "auto"`) || !strings.Contains(string(got), `data-profile: "x"`) {
					t.Fatalf("tier sync rewrote a decoy property: %s", got)
				}
			}
			// Second run must be a no-op so boot does not rewrite the file.
			before, err := os.Stat(service.ConfigLocal())
			if err != nil {
				t.Fatal(err)
			}
			service.syncConfigLocalTier("lite")
			after, err := os.Stat(service.ConfigLocal())
			if err != nil {
				t.Fatal(err)
			}
			if !before.ModTime().Equal(after.ModTime()) {
				t.Fatal("tier sync rewrote an already-correct config.local.js")
			}
		})
	}
}

func TestSyncConfigLocalTierLeavesMissingFileAlone(t *testing.T) {
	service := testService(t)
	service.syncConfigLocalTier("lite")
	if _, err := os.Stat(service.ConfigLocal()); !os.IsNotExist(err) {
		t.Fatalf("tier sync created config.local.js: %v", err)
	}
}
