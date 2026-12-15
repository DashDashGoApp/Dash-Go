package weather

import (
	"fmt"
	"net/http"
	"strconv"
	"time"
)

// handleKeylessRadarTile proxies the two keyless radar layers 1.5.26 fetched
// browser-direct: RainViewer (frame tiles from the server-side index) and NOAA
// WMS (a per-tile GetMap). Gating order matches the keyed proxy exactly.
func (s *Service) handleKeylessRadarTile(w http.ResponseWriter, r *http.Request, provider string) {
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
	target, code, err := s.radarKeylessTileURL(r, provider, z, x, y)
	if err != nil {
		s.err(w, err.Error(), code)
		return
	}
	s.serveTile(w, r, target, weatherOutboundUserAgent, "radar-"+provider, radarKeylessTileTTL, "radar provider returned no tile")
}

// radarKeylessTileURL builds the upstream layer URL for a keyless provider and
// names the HTTP status a bad request deserves.
func (s *Service) radarKeylessTileURL(r *http.Request, provider string, z, x, y int) (string, int, error) {
	switch provider {
	case "nws":
		return nwsWMSTileURL(z, x, y), 0, nil
	case "rainviewer":
		frame, err := s.radarFrameForT(r.Context(), r.URL.Query().Get("t"))
		if err != nil {
			return "", http.StatusServiceUnavailable, err
		}
		target, err := rainViewerTileURL(frame.Host, frame.Path, z, x, y)
		if err != nil {
			return "", http.StatusBadGateway, err
		}
		return target, 0, nil
	default:
		return "", http.StatusBadRequest, fmt.Errorf("provider is not available through the keyless proxy")
	}
}

func writeTile(w http.ResponseWriter, e tileCacheEntry) {
	secs := int(time.Until(e.exp).Seconds())
	if secs < 0 {
		secs = 0
	}
	w.Header().Set("Content-Type", e.ctype)
	w.Header().Set("Cache-Control", "private, max-age="+strconv.Itoa(secs))
	w.Header().Set("X-Content-Type-Options", "nosniff")
	_, _ = w.Write(e.data)
}
