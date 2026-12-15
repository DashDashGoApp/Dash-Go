package main

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/DashDashGoApp/Dash-Go/app/internal/fileio"
)

// A v1.5.26 install carries a stored `profile` name in settings.json and in
// config/config.local.js. The single-tier release keeps every saved value the
// preset owned, drops the name, and derives the tier from the board.
const zeroModel = "Raspberry Pi Zero 2 W Rev 1.0"

func profileAlerts(enabled bool, severity string) map[string]any {
	return map[string]any{"enabled": enabled, "refreshMinutes": float64(5), "minSeverity": severity}
}

func v1526Settings(profile string, weeksAbove, weeksBelow, rowHeight, sidebarWidth float64, maps bool, alerts map[string]any) map[string]any {
	return map[string]any{
		"profile": profile, "showSeconds": true, "weeksAbove": weeksAbove, "weeksBelow": weeksBelow,
		"rowHeight": rowHeight, "sidebarWidth": sidebarWidth, "showInteractiveMaps": maps,
		"weatherAlerts": alerts, "fontPreset": "readable", "tempUnit": "fahrenheit",
	}
}

func wantDerivedTier(model string) string {
	if strings.Contains(model, "Zero") {
		return "lite"
	}
	return "balanced"
}

func hasProfileValue(body, tier string) bool {
	return strings.Contains(body, `profile: "`+tier+`"`)
}

func writeConfigLocal(t *testing.T, a *app, body string) {
	t.Helper()
	if err := os.WriteFile(a.configLocal, []byte(body), 0644); err != nil {
		t.Fatal(err)
	}
}

func readJSONMap(t *testing.T, path string) map[string]any {
	t.Helper()
	b, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var values map[string]any
	if err := json.Unmarshal(b, &values); err != nil {
		t.Fatalf("%s is not a JSON object: %v", filepath.Base(path), err)
	}
	return values
}

func TestV1526SettingsMigrateToDerivedTierKeepingSavedValues(t *testing.T) {
	alertsOn := profileAlerts(true, "moderate")
	alertsOff := profileAlerts(false, "severe")
	cases := []struct {
		name    string
		model   string
		profile string
		values  map[string]any
	}{
		{"lite", zeroModel, "lite", v1526Settings("lite", 1, 8, 205, 370, false, alertsOn)},
		{"balanced", zeroModel, "balanced", v1526Settings("balanced", 2, 10, 210, 380, false, alertsOn)},
		{"enhanced", "", "enhanced", v1526Settings("enhanced", 3, 12, 218, 400, true, alertsOn)},
		{"custom-overrides", "", "balanced", func() map[string]any {
			v := v1526Settings("balanced", 2, 9, 220, 380, false, alertsOff)
			return v
		}()},
		{"zero2", zeroModel, "zero2", v1526Settings("zero2", 1, 8, 205, 370, false, alertsOn)},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			t.Setenv("DASHGO_DEVICE_MODEL", tc.model)
			a := testProfileApp(t)
			if err := fileio.WriteJSON(a.settingsFile, tc.values); err != nil {
				t.Fatal(err)
			}
			writeConfigLocal(t, a, "window.DASHBOARD_LOCAL = {\n  theme: \"paper\",\n  profile: \""+tc.profile+"\",\n  showSeconds: false,\n};\n")
			a.ensureSettingsSafeAtBoot()

			saved := readJSONMap(t, a.settingsFile)
			if _, present := saved["profile"]; present {
				t.Fatalf("settings.json still stores profile: %#v", saved["profile"])
			}
			lastGood := readJSONMap(t, a.lastGoodSettingsFile())
			if _, present := lastGood["profile"]; present {
				t.Fatalf(".last-good still stores profile: %#v", lastGood["profile"])
			}
			for key, want := range tc.values {
				if key == "profile" {
					continue
				}
				if got := saved[key]; !reflect.DeepEqual(got, want) {
					t.Fatalf("saved %s changed: got %#v want %#v", key, got, want)
				}
			}
			wantTier := wantDerivedTier(tc.model)
			body, err := os.ReadFile(a.configLocal)
			if err != nil {
				t.Fatal(err)
			}
			if !hasProfileValue(string(body), wantTier) {
				t.Fatalf("config.local.js does not carry the derived tier %q: %s", wantTier, body)
			}
			payload := a.profilePayload()
			if payload["base"] != wantTier || payload["current"] == tc.profile && tc.profile != wantTier {
				t.Fatalf("derived payload base=%v current=%v want tier %q", payload["base"], payload["current"], wantTier)
			}
			rec := httptest.NewRecorder()
			req := httptest.NewRequest(http.MethodGet, "/api/profile", nil)
			req.RemoteAddr = "127.0.0.1:12345"
			a.handle(rec, req)
			if rec.Code != http.StatusOK {
				t.Fatalf("GET /api/profile status=%d", rec.Code)
			}
			var got map[string]any
			if err := json.Unmarshal(rec.Body.Bytes(), &got); err != nil {
				t.Fatal(err)
			}
			if got["base"] != wantTier {
				t.Fatalf("GET /api/profile base=%v want %q", got["base"], wantTier)
			}
		})
	}
}

func TestFreshInstallProfilePayloadIsBalancedWithoutSeedingSettings(t *testing.T) {
	t.Setenv("DASHGO_DEVICE_MODEL", "")
	a := testProfileApp(t)
	payload := a.profilePayload()
	if payload["base"] != "balanced" || payload["current"] != "balanced" {
		t.Fatalf("fresh payload=%#v", payload)
	}
	if _, err := os.Stat(a.settingsFile); !os.IsNotExist(err) {
		t.Fatalf("profile payload created user settings: %v", err)
	}
}
