package weather

import (
	"context"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"time"
)

const radarProxyRequestLimit = 90

// radarTileMaxZoom is the radar pyramid cap: a regional sweep asks for zoom 6
// or 7, so anything deeper is a caller error, not a workload.
const radarTileMaxZoom = 12

// radarProxyRequestDeadline bounds one keyed-proxy tile request end to end.
const radarProxyRequestDeadline = 12 * time.Second

// One shared transport keeps TLS sessions and idle connections warm across
// keyed-proxy tile requests so a radar sweep does not pay a fresh handshake
// per tile. The per-request deadline is supplied through the request context,
// never the client.
var radarHTTPClient = &http.Client{
	Transport: &http.Transport{
		Proxy:                 http.ProxyFromEnvironment,
		DialContext:           (&net.Dialer{Timeout: 3 * time.Second, KeepAlive: 30 * time.Second}).DialContext,
		MaxIdleConns:          8,
		MaxIdleConnsPerHost:   4,
		IdleConnTimeout:       30 * time.Second,
		TLSHandshakeTimeout:   5 * time.Second,
		ResponseHeaderTimeout: 10 * time.Second,
		ForceAttemptHTTP2:     true,
	},
}

func (s *Service) radarAllowRequest(provider string) bool {
	return s.allowRequestN(provider, radarProxyRequestLimit)
}

// allowRequestN is the sliding one-minute upstream cap with an explicit limit.
func (s *Service) allowRequestN(provider string, limit int) bool {
	s.radarMu.Lock()
	defer s.radarMu.Unlock()
	if s.radarRequestTimes == nil {
		s.radarRequestTimes = map[string][]time.Time{}
	}
	now := time.Now()
	old := s.radarRequestTimes[provider]
	kept := make([]time.Time, 0, len(old))
	for _, ts := range old {
		if now.Sub(ts) < time.Minute {
			kept = append(kept, ts)
		}
	}
	if len(kept) >= limit {
		s.radarRequestTimes[provider] = kept
		return false
	}
	s.radarRequestTimes[provider] = append(kept, now)
	return true
}

func radarTileCoordinates(r *http.Request) (int, int, int, error) {
	return tileCoordinates(r, radarTileMaxZoom)
}

func (s *Service) radarTileURL(provider string, z, x, y int) (string, error) {
	provider = radarNormalizeProviderID(provider)
	switch provider {
	case "tomorrow":
		key := s.radarKey(provider, "DASH_RADAR_TOMORROW_KEY")
		if key == "" {
			return "", fmt.Errorf("radar provider needs an API key")
		}
		return "https://api.tomorrow.io/v4/map/tile/" + strconv.Itoa(z) + "/" + strconv.Itoa(x) + "/" + strconv.Itoa(y) + "/precipitationIntensity/now.png?apikey=" + url.QueryEscape(key), nil
	case "weatherbit":
		key := s.radarKey(provider, "DASH_RADAR_WEATHERBIT_KEY")
		if key == "" {
			return "", fmt.Errorf("radar provider needs an API key")
		}
		return "https://maps.weatherbit.io/v2.0/singleband/catprecipdbz/latest/" + strconv.Itoa(z) + "/" + strconv.Itoa(x) + "/" + strconv.Itoa(y) + ".png?key=" + url.QueryEscape(key), nil
	case "xweather":
		id := s.radarKey(provider, "DASH_RADAR_XWEATHER_ID")
		secret := s.radarKey(provider, "DASH_RADAR_XWEATHER_SECRET")
		if id == "" || secret == "" {
			return "", fmt.Errorf("radar provider needs an API key")
		}
		return "https://maps.api.xweather.com/" + url.PathEscape(id) + "_" + url.PathEscape(secret) + "/radar/" + strconv.Itoa(z) + "/" + strconv.Itoa(x) + "/" + strconv.Itoa(y) + "/current.png", nil
	default:
		return "", fmt.Errorf("provider is not available through the keyed proxy")
	}
}

// handleRadarTile serves ONE radar layer. Keyed providers keep their original
// path unchanged (below); the two keyless providers 1.5.26's browser fetched
// directly — RainViewer's tiles and NOAA's WMS — are proxied here so a
// loopback-only kiosk can paint them. `custom_xyz` stays browser-direct and is
// still refused, exactly as before.
func (s *Service) handleRadarTile(w http.ResponseWriter, r *http.Request) {
	provider := radarNormalizeProviderID(r.URL.Query().Get("provider"))
	spec, known := radarProviderSpecs[provider]
	if !known {
		s.err(w, "unsupported radar provider", http.StatusBadRequest)
		return
	}
	if !spec.KeyRequired {
		if provider == "rainviewer" || provider == "nws" {
			s.handleKeylessRadarTile(w, r, provider)
			return
		}
		s.err(w, "unsupported radar provider", http.StatusBadRequest)
		return
	}
	s.handleKeyedRadarTile(w, r, provider)
}

// handleKeyedRadarTile is the original keyed proxy, unchanged: known keyed
// provider, backoff gate, network gate, rate limit, coordinates, keyed URL.
func (s *Service) handleKeyedRadarTile(w http.ResponseWriter, r *http.Request, provider string) {
	if until, reason, _, active := s.providerBackoffActive("radar-" + provider); active {
		w.Header().Set("Retry-After", strconv.FormatInt(max(int64(1), int64(time.Until(until).Seconds())), 10))
		s.err(w, "radar provider is cooling down: "+reason, http.StatusServiceUnavailable)
		return
	}
	if !s.networkLikelyAvailable() {
		s.err(w, "radar unavailable: no network", http.StatusServiceUnavailable)
		return
	}
	if !s.radarAllowRequest(provider) {
		s.err(w, "radar request limit reached", http.StatusTooManyRequests)
		return
	}
	z, x, y, err := radarTileCoordinates(r)
	if err != nil {
		s.err(w, err.Error(), http.StatusBadRequest)
		return
	}
	target, err := s.radarTileURL(provider, z, x, y)
	if err != nil {
		s.err(w, err.Error(), http.StatusBadRequest)
		return
	}
	req, err := http.NewRequestWithContext(r.Context(), http.MethodGet, target, nil)
	if err != nil {
		s.err(w, "could not make radar request", http.StatusBadGateway)
		return
	}
	req.Header.Set("User-Agent", weatherOutboundUserAgent)
	ctx, cancel := context.WithTimeout(r.Context(), radarProxyRequestDeadline)
	defer cancel()
	req = req.Clone(ctx)
	resp, err := radarHTTPClient.Do(req)
	if err != nil {
		s.noteProviderBackoff("radar-"+provider, err)
		s.err(w, "radar provider request failed", http.StatusBadGateway)
		return
	}
	defer resp.Body.Close()
	if resp.StatusCode < 200 || resp.StatusCode > 299 {
		err := fmt.Errorf("upstream returned HTTP %d", resp.StatusCode)
		s.noteProviderBackoff("radar-"+provider, err)
		s.err(w, "radar provider is unavailable", http.StatusBadGateway)
		return
	}
	contentType := strings.TrimSpace(resp.Header.Get("Content-Type"))
	if !strings.HasPrefix(strings.ToLower(contentType), "image/") {
		contentType = "image/png"
	}
	b, err := io.ReadAll(io.LimitReader(resp.Body, 4*1024*1024))
	if err != nil || len(b) == 0 {
		if err == nil {
			err = fmt.Errorf("empty tile response")
		}
		s.noteProviderBackoff("radar-"+provider, err)
		s.err(w, "radar provider returned no tile", http.StatusBadGateway)
		return
	}
	s.clearProviderBackoff("radar-" + provider)
	w.Header().Set("Content-Type", contentType)
	w.Header().Set("Cache-Control", "private, max-age=90")
	w.Header().Set("X-Content-Type-Options", "nosniff")
	_, _ = w.Write(b)
}
