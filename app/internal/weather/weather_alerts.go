package weather

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/url"
	"sync"
	"time"

	"github.com/DashDashGoApp/Dash-Go/app/internal/jsonutil"
)

// The active-alerts document is the SAME query the 1.5.26 web UI makes from the
// browser (`CONFIG.nwsApi + "/alerts/active?point=lat,lon"`, settings-alerts.js:43-46).
// The control server now makes it on the dashboard's behalf and folds the
// result into the existing /api/weather payload, so the native kiosk needs no
// egress of its own and the endpoint ledger gains no new route.
const alertsActivePath = "https://api.weather.gov/alerts/active"

// alertsBaseURL is a variable only so tests can dial an httptest server;
// production always talks to NWS.
var alertsBaseURL = alertsActivePath

const (
	// alertsCacheTTL is 5 minutes, matching CONFIG.weatherAlerts.refreshMinutes,
	// which config-defaults.js:64 ships and settings.ClampProfileWeatherAlerts
	// pins (refreshMinutes is always rewritten to 5 on a profile save), and which
	// boot.js:16 arms the browser's alert poll from. The server's own aggregate
	// weather cache cadence (weatherRefreshMinutes, >= 10 minutes) is a different
	// document: alerts turn over much faster, so 5 minutes is the tighter bound
	// and stays well inside NWS's polling courtesy.
	alertsCacheTTL = 5 * time.Minute
	// alertsRetryTTL keeps a failed lookup from hammering NWS, without pinning an
	// empty banner for a whole refresh window.
	alertsRetryTTL = 30 * time.Second
)

// alertPropertyKeys is the NWS `feature.properties` subset the 1.5.26 UI
// consumes (settings-alerts.js:12-31 and the popup at :141-160). Only keys NWS
// actually supplied are emitted, so the client's `ends || expires` fallback
// still works: an absent `ends` is absent here, not null.
var alertPropertyKeys = []string{
	"event", "severity", "areaDesc", "headline", "description",
	"instruction", "onset", "ends", "expires",
}

// alertsState is the per-Service alerts cache: one location, one TTL window.
// It holds the already-shaped payload so a second /api/weather inside the TTL
// costs no upstream request.
type alertsState struct {
	mu     sync.Mutex
	key    string
	at     time.Time
	ttl    time.Duration
	items  []any
	status map[string]any
}

// alertsPayload returns the `alerts` array plus its `alertsStatus` sidecar for
// the current configured location. It never fails: a disabled gate, an
// out-of-coverage point, or an upstream error all degrade to an empty array
// with a status explaining why, so /api/weather keeps answering 200 with its
// other fields untouched.
func (s *Service) alertsPayload(ctx context.Context) ([]any, map[string]any) {
	cfg := s.Config()
	if !cfg.AlertsEnabled {
		return []any{}, map[string]any{
			"enabled": false, "ok": true, "count": 0, "cacheHit": false,
			"ttlSeconds": int(alertsCacheTTL.Seconds()),
			"reason":     "weatherAlerts.enabled is false",
		}
	}
	key := trimFloat(cfg.Lat) + "," + trimFloat(cfg.Lon)
	if items, status, ok := s.alerts.read(key, time.Now()); ok {
		return items, status
	}
	items, status, ttl := s.fetchAlerts(ctx, cfg)
	s.alerts.write(key, items, status, ttl, time.Now())
	return items, status
}

func (s *Service) fetchAlerts(ctx context.Context, cfg Config) ([]any, map[string]any, time.Duration) {
	status := map[string]any{
		"enabled": true, "ok": false, "count": 0, "cacheHit": false,
		"ttlSeconds": int(alertsCacheTTL.Seconds()),
	}
	if !insideNWSCoverageGo(cfg.Lat, cfg.Lon) {
		status["reason"] = "NWS alerts are US-only; this location is outside coverage"
		return []any{}, status, alertsCacheTTL
	}
	items, err := fetchActiveAlertsGo(ctx, cfg)
	if err != nil {
		status["error"] = err.Error()
		return []any{}, status, alertsRetryTTL
	}
	status["ok"] = true
	status["count"] = len(items)
	status["fetchedAt"] = time.Now().Unix()
	return items, status, alertsCacheTTL
}

// fetchActiveAlertsGo issues the one NWS request, reusing the package's shared
// client, User-Agent, and 4 MiB response cap exactly like every other provider.
func fetchActiveAlertsGo(ctx context.Context, cfg Config) ([]any, error) {
	query := url.Values{}
	query.Set("point", trimFloat(cfg.Lat)+","+trimFloat(cfg.Lon))
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, alertsBaseURL+"?"+query.Encode(), nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("User-Agent", weatherOutboundUserAgent)
	req.Header.Set("Accept", "application/geo+json")
	res, err := weatherHTTPClient.Do(req)
	if err != nil {
		return nil, err
	}
	defer res.Body.Close()
	body, err := readWeatherResponse(ctx, res)
	if err != nil {
		return nil, err
	}
	if res.StatusCode < 200 || res.StatusCode >= 300 {
		return nil, fmt.Errorf("NWS alerts request failed with HTTP %d", res.StatusCode)
	}
	var doc map[string]any
	if err := json.Unmarshal(body, &doc); err != nil {
		return nil, err
	}
	features := jsonutil.List(doc["features"])
	items := make([]any, 0, len(features))
	for _, raw := range features {
		if item := alertPropertiesGo(anyMap(anyMap(raw)["properties"])); item != nil {
			items = append(items, item)
		}
	}
	return items, nil
}

// alertPropertiesGo copies only the properties the UI reads. Ordering and
// filtering stay entirely client-side (the minSeverity rule lives in the
// shared activeAlerts/active_alerts code), so NWS order is preserved here.
func alertPropertiesGo(properties map[string]any) map[string]any {
	if len(properties) == 0 {
		return nil
	}
	item := make(map[string]any, len(alertPropertyKeys))
	for _, key := range alertPropertyKeys {
		if value := jsonutil.StringValue(properties[key]); value != "" {
			item[key] = value
		}
	}
	return item
}

func (st *alertsState) read(key string, now time.Time) ([]any, map[string]any, bool) {
	st.mu.Lock()
	defer st.mu.Unlock()
	if st.items == nil || st.key != key || st.at.IsZero() || st.ttl <= 0 || now.Sub(st.at) >= st.ttl {
		return nil, nil, false
	}
	status := make(map[string]any, len(st.status)+1)
	for k, v := range st.status {
		status[k] = v
	}
	status["cacheHit"] = true
	return append([]any{}, st.items...), status, true
}

func (st *alertsState) write(key string, items []any, status map[string]any, ttl time.Duration, now time.Time) {
	st.mu.Lock()
	defer st.mu.Unlock()
	st.key, st.at, st.ttl = key, now, ttl
	st.items = append([]any{}, items...)
	st.status = status
}

// weatherAlertsEnabledGo mirrors the browser gate: `CONFIG.weatherAlerts.enabled`
// (config-defaults.js:64) as clamped by settings.ClampProfileWeatherAlerts,
// where a missing flag means enabled.
func weatherAlertsEnabledGo(settings map[string]any) bool {
	raw, ok := settings["weatherAlerts"].(map[string]any)
	if !ok {
		return true
	}
	if value, present := raw["enabled"]; present {
		return jsonutil.Truthy(value)
	}
	return true
}
