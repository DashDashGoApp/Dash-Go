package weather

import (
	"net/http"
	"strconv"
	"time"
)

// mapTileRequestLimit is the base map's own upstream budget per minute. A
// full-screen interactive-map view is ~40 tiles, so radar's 90 refused the
// THIRD zoom preset in a minute (the stage went black until the window
// cleared, FX109b). 400 is ~10 user-driven views a minute — what a browser on
// osm.org fetches — and stays behind the 2-slot upstream concurrency, the
// tile cache, the User-Agent and the provider backoff OSM's policy asks for.
const mapTileRequestLimit = 400

// handleMapTile is `/api/map/tile?z=&x=&y=`: the OSM base map 1.5.26's browser
// fetched directly (radar-overlay.js:107). It is the one base-map route both
// the radar stage and the native interactive map use.
//
// A tile already in the local cache is served BEFORE the backoff, network and
// request-cap checks: those guard the upstream (OSM's tile policy), and a cache
// hit never reaches it. Counting hits against the 90-a-minute cap made the
// interactive map (up to 45 tiles a view) blank itself after two zoom taps
// even when every tile was cached (FX109).
func (s *Service) handleMapTile(w http.ResponseWriter, r *http.Request) {
	z, x, y, err := tileCoordinates(r, mapTileMaxZoom)
	if err != nil {
		s.err(w, err.Error(), http.StatusBadRequest)
		return
	}
	target := osmTileURL(z, x, y)
	if e, ok := s.tileCacheLookup(target); ok {
		writeTile(w, e)
		return
	}
	if until, reason, _, active := s.providerBackoffActive("map-osm"); active {
		w.Header().Set("Retry-After", strconv.FormatInt(max(int64(1), int64(time.Until(until).Seconds())), 10))
		s.err(w, "map tiles are cooling down: "+reason, http.StatusServiceUnavailable)
		return
	}
	if !s.networkLikelyAvailable() {
		s.err(w, "map tiles unavailable: no network", http.StatusServiceUnavailable)
		return
	}
	if !s.allowRequestN("osm", mapTileRequestLimit) {
		s.err(w, "map tile request limit reached", http.StatusTooManyRequests)
		return
	}
	s.serveTile(w, r, target, s.tileUserAgent(), "map-osm", osmDefaultTTL, "map tile unavailable")
}
