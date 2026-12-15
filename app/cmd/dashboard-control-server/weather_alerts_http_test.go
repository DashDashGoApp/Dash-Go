package main

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"reflect"
	"testing"
	"time"
)

// weatherAlertsRouteApp is a control-server app whose weather provider is a
// local fixture server (never the internet) and whose settings are the JSON
// given here. Alerts are either disabled or the point is outside NWS coverage,
// so this test exercises the real /api/weather route without any egress.
func weatherAlertsRouteApp(t *testing.T, extra string) *app {
	t.Helper()
	today := time.Now().Format("2006-01-02")
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_ = json.NewEncoder(w).Encode(map[string]any{
			"current": map[string]any{"temperature_2m": 71.0, "apparent_temperature": 71.0, "weather_code": 1, "wind_speed_10m": 4.0, "relative_humidity_2m": 50},
			"daily":   map[string]any{"time": []string{today}, "weather_code": []int{1}, "temperature_2m_max": []float64{75}, "temperature_2m_min": []float64{60}},
			"hourly":  map[string]any{"time": []string{today + "T00:00"}, "temperature_2m": []float64{65}, "weather_code": []int{1}, "precipitation_probability": []int{0}},
		})
	}))
	t.Cleanup(ts.Close)
	a := testApp(t)
	body := `{"lat":0,"lon":0,"wxApi":"` + ts.URL + `","weatherProviders":["openmeteo"],` + extra + `}`
	if err := os.WriteFile(a.settingsFile, []byte(body), 0644); err != nil {
		t.Fatal(err)
	}
	return a
}

func getWeatherRoute(t *testing.T, a *app) map[string]any {
	t.Helper()
	req := httptest.NewRequest(http.MethodGet, "http://127.0.0.1/api/weather", nil)
	req.RemoteAddr = "127.0.0.1:43210"
	res := httptest.NewRecorder()
	a.handle(res, req)
	if res.Code != http.StatusOK {
		t.Fatalf("/api/weather status=%d body=%s", res.Code, res.Body.String())
	}
	var doc map[string]any
	if err := json.Unmarshal(res.Body.Bytes(), &doc); err != nil {
		t.Fatal(err)
	}
	return doc
}

func withoutAlertFields(doc map[string]any) map[string]any {
	out := map[string]any{}
	for k, v := range doc {
		if k == "alerts" || k == "alertsStatus" || k == "cache" {
			continue
		}
		out[k] = v
	}
	return out
}

func TestWeatherRouteCarriesAlertsArrayAndKeepsDocument(t *testing.T) {
	cases := []struct {
		name    string
		extra   string
		enabled bool
		ok      bool
	}{
		{name: "disabled gate", extra: `"weatherAlerts":{"enabled":false}`, enabled: false, ok: true},
		{name: "outside coverage", extra: `"weatherAlerts":{"enabled":true}`, enabled: true, ok: false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			a := weatherAlertsRouteApp(t, tc.extra)
			first := getWeatherRoute(t, a)
			alerts, isList := first["alerts"].([]any)
			if !isList || len(alerts) != 0 {
				t.Fatalf("alerts=%#v want []", first["alerts"])
			}
			status, isMap := first["alertsStatus"].(map[string]any)
			if !isMap {
				t.Fatalf("alertsStatus=%#v", first["alertsStatus"])
			}
			if status["enabled"] != tc.enabled || status["ok"] != tc.ok {
				t.Fatalf("alertsStatus=%#v", status)
			}
			// The route is still the same document: a second answering pass
			// differs only in the cache marker.
			second := getWeatherRoute(t, a)
			if !reflect.DeepEqual(withoutAlertFields(first), withoutAlertFields(second)) {
				t.Fatalf("weather document changed between calls:\nfirst=%#v\nsecond=%#v", first, second)
			}
			// And it equals the plain payload builder's document minus cache.
			base, ok := a.weatherPayload().(map[string]any)
			if !ok {
				t.Fatal("weatherPayload is not a document")
			}
			if !reflect.DeepEqual(withoutAlertFields(first), withoutAlertFields(base)) {
				t.Fatalf("alerts changed the served document:\nserved=%#v\nbase=%#v", first, base)
			}
			if first["current"] == nil || first["daily"] == nil || first["location"] == nil {
				t.Fatalf("weather fields missing: %#v", first)
			}
		})
	}
}
