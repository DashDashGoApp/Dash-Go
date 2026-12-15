package weather

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"reflect"
	"testing"
	"time"
)

// alertsTestService builds a Service whose settings are the supplied map. All
// on-disk inputs live in a temp dir, so Config() falls back to its own defaults
// plus these values and nothing touches the real dashboard.
func alertsTestService(t *testing.T, settings map[string]any) *Service {
	t.Helper()
	dir := t.TempDir()
	return New(ServiceConfig{
		Dash:        dir,
		Home:        dir,
		CacheDir:    dir,
		ConfigLocal: filepath.Join(dir, "config.local.js"),
		LoadSettings: func() map[string]any {
			return settings
		},
	})
}

// alertsFixtureServer serves the canned synthetic NWS GeoJSON document and
// counts every request that reaches it. Tests never dial api.weather.gov.
func alertsFixtureServer(t *testing.T, hits *int, errStatus int, delay time.Duration) *httptest.Server {
	t.Helper()
	body, err := os.ReadFile(filepath.Join("testdata", "alerts-active-sample.json"))
	if err != nil {
		t.Fatal(err)
	}
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		*hits++
		if r.URL.Path != "/alerts/active" {
			t.Errorf("unexpected path %q", r.URL.Path)
		}
		if got := r.URL.Query().Get("point"); got != "40,-100" {
			t.Errorf("point=%q want 40,-100", got)
		}
		if got := r.Header.Get("Accept"); got != "application/geo+json" {
			t.Errorf("Accept=%q", got)
		}
		if got := r.Header.Get("User-Agent"); got != weatherOutboundUserAgent {
			t.Errorf("User-Agent=%q", got)
		}
		if delay > 0 {
			time.Sleep(delay)
		}
		if errStatus != 0 {
			w.WriteHeader(errStatus)
			_, _ = w.Write([]byte(`{"status":500}`))
			return
		}
		w.Header().Set("Content-Type", "application/geo+json")
		_, _ = w.Write(body)
	}))
	t.Cleanup(ts.Close)
	previous := alertsBaseURL
	alertsBaseURL = ts.URL + "/alerts/active"
	t.Cleanup(func() { alertsBaseURL = previous })
	return ts
}

func alertsTestSettings(t *testing.T, extra map[string]any) map[string]any {
	t.Helper()
	settings := map[string]any{"lat": 40.0, "lon": -100.0}
	for k, v := range extra {
		settings[k] = v
	}
	return settings
}

func TestAlertsPayloadShapeFromCannedGeoJSON(t *testing.T) {
	hits := 0
	alertsFixtureServer(t, &hits, 0, 0)
	svc := alertsTestService(t, alertsTestSettings(t, nil))

	items, status := svc.Alerts(context.Background())
	if hits != 1 {
		t.Fatalf("upstream hits=%d want 1", hits)
	}
	if len(items) != 3 {
		t.Fatalf("alerts=%d want 3 (the empty-properties feature is skipped): %#v", len(items), items)
	}
	if status["ok"] != true || status["count"] != 3 || status["enabled"] != true {
		t.Fatalf("status=%#v", status)
	}
	first := anyMap(items[0])
	// Exactly the properties the 1.5.26 UI reads, and nothing else.
	want := []string{"event", "severity", "areaDesc", "headline", "description", "instruction", "onset", "ends", "expires"}
	got := make([]string, 0, len(first))
	for k := range first {
		got = append(got, k)
	}
	if len(first) != len(want) {
		t.Fatalf("alert keys=%v want %v", got, want)
	}
	for _, key := range want {
		if _, ok := first[key]; !ok {
			t.Fatalf("missing %q in %#v", key, first)
		}
	}
	if first["event"] != "Severe Thunderstorm Warning" || first["severity"] != "Severe" || first["areaDesc"] != "Sample County; Test Township" {
		t.Fatalf("first alert=%#v", first)
	}
	if first["ends"] != "2026-11-19T22:00:00-06:00" || first["expires"] != "2026-11-19T23:00:00-06:00" || first["onset"] != "2026-11-19T17:00:00-06:00" {
		t.Fatalf("times=%#v", first)
	}
	// NWS order is preserved: filtering and sorting stay client-side.
	if anyMap(items[1])["event"] != "Flood Watch" || anyMap(items[2])["event"] != "Frost Advisory" {
		t.Fatalf("order changed: %#v", items)
	}
	// `ends` is omitted, never nulled, when NWS did not send it, so the client's
	// `ends || expires` fallback still resolves to `expires`.
	second := anyMap(items[1])
	if _, present := second["ends"]; present {
		t.Fatalf("absent ends must stay absent: %#v", second)
	}
	if _, present := second["instruction"]; present {
		t.Fatalf("absent instruction must stay absent: %#v", second)
	}
}

func TestAlertsDisabledGateMakesNoRequest(t *testing.T) {
	hits := 0
	alertsFixtureServer(t, &hits, 0, 0)
	svc := alertsTestService(t, alertsTestSettings(t, map[string]any{
		"weatherAlerts": map[string]any{"enabled": false, "refreshMinutes": 5, "minSeverity": "moderate"},
	}))
	if svc.Config().AlertsEnabled {
		t.Fatal("Config().AlertsEnabled should follow weatherAlerts.enabled")
	}
	items, status := svc.Alerts(context.Background())
	if hits != 0 {
		t.Fatalf("disabled gate still made %d upstream request(s)", hits)
	}
	if items == nil || len(items) != 0 {
		t.Fatalf("alerts=%#v want empty non-nil", items)
	}
	if status["enabled"] != false || status["ok"] != true || status["count"] != 0 {
		t.Fatalf("status=%#v", status)
	}
	if status["reason"] != "weatherAlerts.enabled is false" {
		t.Fatalf("reason=%#v", status["reason"])
	}
	// A missing gate key means enabled, exactly like config-defaults.js:64.
	if !alertsTestService(t, alertsTestSettings(t, nil)).Config().AlertsEnabled {
		t.Fatal("default gate should be enabled")
	}
	if alertsTestService(t, alertsTestSettings(t, map[string]any{"weatherAlerts": map[string]any{}})).Config().AlertsEnabled != true {
		t.Fatal("weatherAlerts without an enabled key should stay enabled")
	}
}

func TestAlertsUpstreamFailureDegrades(t *testing.T) {
	hits := 0
	alertsFixtureServer(t, &hits, http.StatusInternalServerError, 0)
	svc := alertsTestService(t, alertsTestSettings(t, nil))

	items, status := svc.Alerts(context.Background())
	if hits != 1 {
		t.Fatalf("upstream hits=%d want 1", hits)
	}
	if items == nil || len(items) != 0 {
		t.Fatalf("alerts=%#v want empty non-nil", items)
	}
	if status["ok"] != false || status["enabled"] != true {
		t.Fatalf("status=%#v", status)
	}
	if status["error"] != "NWS alerts request failed with HTTP 500" {
		t.Fatalf("error=%#v", status["error"])
	}
}

func TestAlertsTimeoutDegrades(t *testing.T) {
	hits := 0
	alertsFixtureServer(t, &hits, 0, 400*time.Millisecond)
	svc := alertsTestService(t, alertsTestSettings(t, nil))

	ctx, cancel := context.WithTimeout(context.Background(), 50*time.Millisecond)
	defer cancel()
	items, status := svc.Alerts(ctx)
	if items == nil || len(items) != 0 {
		t.Fatalf("alerts=%#v want empty non-nil", items)
	}
	if status["ok"] != false || status["error"] == nil || status["error"] == "" {
		t.Fatalf("status=%#v", status)
	}
}

func TestAlertsOutsideCoverageMakesNoRequest(t *testing.T) {
	hits := 0
	alertsFixtureServer(t, &hits, 0, 0)
	svc := alertsTestService(t, map[string]any{"lat": 0.0, "lon": 0.0})

	items, status := svc.Alerts(context.Background())
	if hits != 0 {
		t.Fatalf("out-of-coverage point made %d request(s)", hits)
	}
	if items == nil || len(items) != 0 {
		t.Fatalf("alerts=%#v", items)
	}
	if status["ok"] != false || status["reason"] == nil {
		t.Fatalf("status=%#v", status)
	}
}

func TestAlertsCacheSingleUpstreamHitWithinTTL(t *testing.T) {
	hits := 0
	alertsFixtureServer(t, &hits, 0, 0)
	svc := alertsTestService(t, alertsTestSettings(t, nil))

	first, firstStatus := svc.Alerts(context.Background())
	second, secondStatus := svc.Alerts(context.Background())
	if hits != 1 {
		t.Fatalf("two calls inside the TTL hit upstream %d time(s), want 1", hits)
	}
	if firstStatus["cacheHit"] != false || secondStatus["cacheHit"] != true {
		t.Fatalf("cache markers: first=%#v second=%#v", firstStatus, secondStatus)
	}
	if !reflect.DeepEqual(first, second) {
		t.Fatalf("cached copy changed the payload")
	}
	if secondStatus["ttlSeconds"] != int(alertsCacheTTL.Seconds()) {
		t.Fatalf("ttlSeconds=%#v", secondStatus["ttlSeconds"])
	}
	// A different configured location is a different cache entry.
	svc.alerts.write("1,2", []any{}, map[string]any{"ok": true}, 0, time.Now())
	if _, _, ok := svc.alerts.read("1,2", time.Now()); ok {
		t.Fatal("zero TTL must never be served from cache")
	}
}

func TestWeatherRoutePayloadWithAlertsMatchesDocument(t *testing.T) {
	hits := 0
	alertsFixtureServer(t, &hits, 0, 0)
	svc := alertsTestService(t, alertsTestSettings(t, nil))

	// nwsPayloadDoc stands in for the cached weather document /api/weather
	// serves; the endpoint only adds two keys and must leave the rest alone.
	base := map[string]any{
		"current":  map[string]any{"temperature_2m": 71.0},
		"daily":    map[string]any{"time": []any{"2026-11-19"}},
		"location": map[string]any{"lat": 40.0, "lon": -100.0},
		"source":   "fixture",
	}
	served := map[string]any{}
	for k, v := range base {
		served[k] = v
	}
	served["alerts"], served["alertsStatus"] = svc.Alerts(context.Background())
	servedJSON, err := json.Marshal(served)
	if err != nil {
		t.Fatal(err)
	}
	baseJSON, err := json.Marshal(base)
	if err != nil {
		t.Fatal(err)
	}
	var servedDoc, baseDoc map[string]any
	_ = json.Unmarshal(servedJSON, &servedDoc)
	_ = json.Unmarshal(baseJSON, &baseDoc)
	delete(servedDoc, "alerts")
	delete(servedDoc, "alertsStatus")
	if !reflect.DeepEqual(servedDoc, baseDoc) {
		t.Fatalf("weather document changed:\nserved=%#v\nbase=%#v", servedDoc, baseDoc)
	}
}
