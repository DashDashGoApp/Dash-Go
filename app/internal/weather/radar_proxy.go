package weather

import (
	"fmt"
	"math"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"
)

// The three upstream hosts 1.5.26's browser dialled directly. They are
// variables only so tests can dial an httptest server; production always talks
// to the public hosts named in `app/ui/js/radar-overlay.js` (v1.5.26).
var (
	// osmTileBaseURL is `radarBaseTileURL`'s `https://tile.openstreetmap.org`
	// (radar-overlay.js:107).
	osmTileBaseURL = "https://tile.openstreetmap.org"
	// nwsWMSBaseURL is `radarNwsTileURL`'s NOAA GeoServer endpoint
	// (radar-overlay.js:111).
	nwsWMSBaseURL = "https://opengeo.ncep.noaa.gov/geoserver/conus/conus_bref_qcd/ows"
	// rainViewerHostAllowed keeps a compromised or poisoned frame index from
	// turning the tile route into a general URL fetcher. Tests replace it. The
	// match is on the registrable domain itself or a dot-separated subdomain:
	// a bare suffix test let look-alikes such as `evilrainviewer.com` through.
	rainViewerHostAllowed = func(host string) bool {
		u, err := url.Parse(host)
		if err != nil || u.Scheme != "https" {
			return false
		}
		name := strings.ToLower(u.Hostname())
		return name == "rainviewer.com" || strings.HasSuffix(name, ".rainviewer.com")
	}
)

const (
	// mapTileMaxZoom is OSM's own raster ceiling. Radar stays at the tighter
	// radarTileCoordinates cap (12) because a sweep only ever asks for 6 or 7.
	mapTileMaxZoom = 19

	// The tile cache is deliberately small: a Pi Zero 2 W serves a 3x3 base
	// window plus one animated frame at a time, and 6 MiB holds ~400 15 KB
	// raster tiles — the base window, the timeline's current frame and the
	// future interactive map, with nothing unbounded behind it.
	tileCacheMaxBytes   = 6 << 20
	tileCacheMaxEntries = 256
	tileMaxBytes        = 4 << 20
	tileRequestDeadline = 10 * time.Second

	// osmDefaultTTL is used only when OSM omits Cache-Control; its tiles ship
	// `max-age=604800`. Respecting the upstream header is the policy
	// requirement, so this is a fallback, not the rule.
	osmDefaultTTL       = 24 * time.Hour
	radarKeylessTileTTL = 90 * time.Second
	tileCacheMaxTTL     = 7 * 24 * time.Hour
	tileCacheMinTTL     = 15 * time.Second

	// osmTileUserAgentFallback names the app and version when <dash>/VERSION is
	// unreadable. OSM's tile usage policy requires a descriptive User-Agent;
	// 1.5.26 sent the browser's, which named neither the app nor the kiosk.
	osmTileUserAgentFallback = "Dash-Go/2.0.0 (+https://github.com/DashDashGoApp/Dash-Go)"
)

// tileCacheEntry is one cached raster tile. The byte slice is the upstream
// body as served; `exp` is the upstream Cache-Control window clamped into
// [tileCacheMinTTL, tileCacheMaxTTL].
type tileCacheEntry struct {
	data  []byte
	ctype string
	exp   time.Time
}

// tileCoordinates validates `z`, `x` and `y` against the Web Mercator pyramid.
// `maxZoom` is caller-supplied so the radar route keeps its 0..12 contract while
// the map route can reach OSM's 19.
func tileCoordinates(r *http.Request, maxZoom int) (int, int, int, error) {
	q := r.URL.Query()
	z, err := strconv.Atoi(q.Get("z"))
	if err != nil || z < 0 || z > maxZoom {
		return 0, 0, 0, fmt.Errorf("invalid zoom")
	}
	x, err := strconv.Atoi(q.Get("x"))
	if err != nil || x < 0 || x >= 1<<z {
		return 0, 0, 0, fmt.Errorf("invalid tile x")
	}
	y, err := strconv.Atoi(q.Get("y"))
	if err != nil || y < 0 || y >= 1<<z {
		return 0, 0, 0, fmt.Errorf("invalid tile y")
	}
	return z, x, y, nil
}

// osmTileURL is `radarBaseTileURL` ported byte for byte
// (radar-overlay.js:107): base + "/" + z + "/" + x + "/" + y + ".png".
func osmTileURL(z, x, y int) string {
	return osmTileBaseURL + "/" + strconv.Itoa(z) + "/" + strconv.Itoa(x) + "/" + strconv.Itoa(y) + ".png"
}

// rainViewerTileURL is `radarRainViewerURL` ported
// (radar-overlay.js:115): host + path + "/256/z/x/y/2/1_1.png". The fixed
// `/2/` (Universal Blue) and `1_1` (smooth, snow) are 1.5.26's free-tier
// contract and stay pinned.
func rainViewerTileURL(host, path string, z, x, y int) (string, error) {
	if !rainViewerHostAllowed(host) {
		return "", fmt.Errorf("radar frame host is not allowed")
	}
	if !strings.HasPrefix(path, "/") {
		return "", fmt.Errorf("radar frame path is not allowed")
	}
	return host + path + "/256/" + strconv.Itoa(z) + "/" + strconv.Itoa(x) + "/" + strconv.Itoa(y) + "/2/1_1.png", nil
}

// jsNumber renders a float the way JavaScript's `String(n)` does for the
// magnitudes a WMS bbox carries (shortest round-trip, plain decimal, no
// exponent). Go's 'f' with precision -1 is the same shortest representation.
func jsNumber(v float64) string { return strconv.FormatFloat(v, 'f', -1, 64) }

// nwsWMSTileURL is `radarNwsTileURL` ported (radar-overlay.js:108-112). The
// query order and encoding are URLSearchParams': insertion order, unreserved
// bytes verbatim, `/`→%2F, `:`→%3A, `,`→%2C. `url.QueryEscape` agrees for every
// byte these values contain, so the builder is literal rather than sorted.
func nwsWMSTileURL(z, x, y int) string {
	n := float64(int64(1) << z)
	lon1 := float64(x)/n*360 - 180
	lon2 := float64(x+1)/n*360 - 180
	lat1 := math.Atan(math.Sinh(math.Pi*(1-2*float64(y+1)/n))) * 180 / math.Pi
	lat2 := math.Atan(math.Sinh(math.Pi*(1-2*float64(y)/n))) * 180 / math.Pi
	bbox := jsNumber(lon1) + "," + jsNumber(lat1) + "," + jsNumber(lon2) + "," + jsNumber(lat2)
	parts := [][2]string{
		{"service", "WMS"},
		{"version", "1.1.1"},
		{"request", "GetMap"},
		{"layers", "conus_bref_qcd"},
		{"styles", ""},
		{"format", "image/png"},
		{"transparent", "TRUE"},
		{"srs", "EPSG:4326"},
		{"bbox", bbox},
		{"width", "256"},
		{"height", "256"},
	}
	pairs := make([]string, 0, len(parts))
	for _, kv := range parts {
		pairs = append(pairs, kv[0]+"="+url.QueryEscape(kv[1]))
	}
	return nwsWMSBaseURL + "?" + strings.Join(pairs, "&")
}

// tileUserAgent is the descriptive User-Agent OSM's usage policy asks for:
// app name, version, and a project URL. It is resolved from `<dash>/VERSION`
// once per Service and cached, so a sweep does not stat a file per tile.
func (s *Service) tileUserAgent() string {
	s.tileMu.Lock()
	defer s.tileMu.Unlock()
	if s.tileUserAgentValue != "" {
		return s.tileUserAgentValue
	}
	version := strings.TrimSpace(strOr(fileioReadString(filepath.Join(s.dash, "VERSION")), ""))
	version = strings.TrimPrefix(version, "v")
	if version == "" {
		s.tileUserAgentValue = osmTileUserAgentFallback
		return s.tileUserAgentValue
	}
	s.tileUserAgentValue = "Dash-Go/" + version + " (+https://github.com/DashDashGoApp/Dash-Go)"
	return s.tileUserAgentValue
}

func fileioReadString(path string) string {
	b, err := os.ReadFile(path)
	if err != nil {
		return ""
	}
	return string(b)
}
