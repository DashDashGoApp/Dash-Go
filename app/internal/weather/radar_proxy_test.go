package weather

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

// stubService returns a Service rooted in temp dirs, with every upstream host
// pointed at a loopback stub by the caller.
func stubService(t *testing.T) *Service {
	t.Helper()
	dash := t.TempDir()
	if err := os.MkdirAll(filepath.Join(dash, "ui", "js"), 0755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dash, "VERSION"), []byte("2.0.0\n"), 0644); err != nil {
		t.Fatal(err)
	}
	return New(ServiceConfig{Dash: dash, Home: t.TempDir(), CacheDir: t.TempDir()})
}

// TestTileURLsMatch1526JS pins the URL builders against strings produced by
// running 1.5.26's own JavaScript (app/ui/js/radar-overlay.js:107-115) in node.
//
// Everything is byte-exact except the two latitude digits inside NOAA's `bbox`:
// the JS derives them with Math.atan/Math.sinh and V8's Math.atan rounds one
// ulp differently from Go's math.Atan (the Go value is in fact the correctly
// rounded one). A ulp at ~36 degrees is ~7e-15 degrees — the same raster pixel —
// so the test holds the structure byte-exact and the bbox values to 1e-9.
func TestTileURLsMatch1526JS(t *testing.T) {
	if got, want := osmTileURL(6, 16, 24), "https://tile.openstreetmap.org/6/16/24.png"; got != want {
		t.Fatalf("osm tile URL\n got %q\nwant %q", got, want)
	}
	cases := []struct {
		z, x, y int
		want    string
	}{
		{6, 16, 24, "https://opengeo.ncep.noaa.gov/geoserver/conus/conus_bref_qcd/ows?service=WMS&version=1.1.1&request=GetMap&layers=conus_bref_qcd&styles=&format=image%2Fpng&transparent=TRUE&srs=EPSG%3A4326&bbox=-90%2C36.59788913307021%2C-84.375%2C40.979898069620134&width=256&height=256"},
		{7, 33, 48, "https://opengeo.ncep.noaa.gov/geoserver/conus/conus_bref_qcd/ows?service=WMS&version=1.1.1&request=GetMap&layers=conus_bref_qcd&styles=&format=image%2Fpng&transparent=TRUE&srs=EPSG%3A4326&bbox=-87.1875%2C38.8225909761771%2C-84.375%2C40.979898069620134&width=256&height=256"},
		{3, 1, 2, "https://opengeo.ncep.noaa.gov/geoserver/conus/conus_bref_qcd/ows?service=WMS&version=1.1.1&request=GetMap&layers=conus_bref_qcd&styles=&format=image%2Fpng&transparent=TRUE&srs=EPSG%3A4326&bbox=-135%2C40.979898069620134%2C-90%2C66.51326044311186&width=256&height=256"},
	}
	for _, c := range cases {
		assertSameWMS(t, nwsWMSTileURL(c.z, c.x, c.y), c.want)
	}
	// `radarRainViewerURL` (radar-overlay.js:115).
	if got, err := rainViewerTileURL("https://tilecache.rainviewer.com", "/v2/radar/1764000000", 6, 16, 24); err != nil || got != "https://tilecache.rainviewer.com/v2/radar/1764000000/256/6/16/24/2/1_1.png" {
		t.Fatalf("rainviewer tile URL=%q err=%v", got, err)
	}
	// A frame host the index should never carry is refused, not dialled.
	if _, err := rainViewerTileURL("https://evil.example", "/v2/radar/1", 6, 16, 24); err == nil {
		t.Fatal("off-host rainviewer frame host was accepted")
	}
}

// assertSameWMS compares a constructed WMS URL with the JS reference: every
// byte outside `bbox` must match exactly; the bbox's four numbers must agree to
// 1e-9 degrees.
func assertSameWMS(t *testing.T, got, want string) {
	t.Helper()
	gPre, gBBox, ok := strings.Cut(got, "bbox=")
	wPre, wBBox, ok2 := strings.Cut(want, "bbox=")
	if !ok || !ok2 {
		t.Fatalf("no bbox in %q / %q", got, want)
	}
	gNums, gSuf, _ := strings.Cut(gBBox, "&")
	wNums, wSuf, _ := strings.Cut(wBBox, "&")
	if gPre != wPre || gSuf != wSuf {
		t.Fatalf("WMS prefix/suffix diverged\n got %q %q\nwant %q %q", gPre, gSuf, wPre, wSuf)
	}
	gv := strings.Split(gNums, "%2C")
	wv := strings.Split(wNums, "%2C")
	if len(gv) != 4 || len(wv) != 4 {
		t.Fatalf("bbox=%q want %q", gNums, wNums)
	}
	for i := range gv {
		gf, err1 := strconv.ParseFloat(gv[i], 64)
		wf, err2 := strconv.ParseFloat(wv[i], 64)
		if err1 != nil || err2 != nil {
			t.Fatalf("bbox value %q / %q is not a number", gv[i], wv[i])
		}
		if diff := gf - wf; diff > 1e-9 || diff < -1e-9 {
			t.Fatalf("bbox[%d]=%q want %q", i, gv[i], wv[i])
		}
	}
}

func TestTileCoordinatesValidation(t *testing.T) {
	bad := []string{
		"/api/map/tile?z=20&x=1&y=1",
		"/api/map/tile?z=-1&x=0&y=0",
		"/api/map/tile?z=abc&x=0&y=0",
		"/api/map/tile?z=2&x=4&y=0",
		"/api/map/tile?z=2&x=0&y=-1",
		"/api/map/tile?z=2&x=0",
	}
	a := stubService(t)
	for _, target := range bad {
		w := httptest.NewRecorder()
		a.handleMapTile(w, httptest.NewRequest(http.MethodGet, target, nil))
		if w.Code != http.StatusBadRequest {
			t.Fatalf("%s status=%d body=%s", target, w.Code, w.Body.String())
		}
	}
	// The radar route keeps its tighter 0..12 cap.
	w := httptest.NewRecorder()
	a.handleRadarTile(w, httptest.NewRequest(http.MethodGet, "/api/radar/tile?provider=nws&z=13&x=0&y=0", nil))
	if w.Code != http.StatusBadRequest {
		t.Fatalf("radar z=13 status=%d", w.Code)
	}
}

// TestMapTileCachesAndSendsUserAgent is the policy test: one upstream request
// per distinct tile, the descriptive User-Agent OSM asks for, and the upstream
// Cache-Control window carried into the local cache.
func TestMapTileCachesAndSendsUserAgent(t *testing.T) {
	var calls atomic.Int64
	var lastUA atomic.Value
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		lastUA.Store(r.Header.Get("User-Agent"))
		if r.URL.Path != "/6/16/24.png" {
			t.Errorf("upstream path=%q", r.URL.Path)
		}
		w.Header().Set("Content-Type", "image/png")
		w.Header().Set("Cache-Control", "max-age=3600")
		_, _ = w.Write([]byte("\x89PNG-tile"))
	}))
	defer upstream.Close()
	old := osmTileBaseURL
	osmTileBaseURL = upstream.URL
	t.Cleanup(func() { osmTileBaseURL = old })

	a := stubService(t)
	for i := 0; i < 3; i++ {
		w := httptest.NewRecorder()
		a.handleMapTile(w, httptest.NewRequest(http.MethodGet, "/api/map/tile?z=6&x=16&y=24", nil))
		if w.Code != http.StatusOK || w.Body.String() != "\x89PNG-tile" {
			t.Fatalf("request %d: status=%d body=%q", i, w.Code, w.Body.String())
		}
		if got := w.Header().Get("Content-Type"); got != "image/png" {
			t.Fatalf("content-type=%q", got)
		}
	}
	if got := calls.Load(); got != 1 {
		t.Fatalf("upstream calls=%d, want 1 (cache hit must not re-fetch)", got)
	}
	ua, _ := lastUA.Load().(string)
	if ua != "Dash-Go/2.0.0 (+https://github.com/DashDashGoApp/Dash-Go)" {
		t.Fatalf("User-Agent=%q", ua)
	}
	// The upstream's max-age becomes the local entry's expiry.
	e, ok := a.tileCacheLookup(osmTileURL(6, 16, 24))
	if !ok || time.Until(e.exp) < 50*time.Minute {
		t.Fatalf("cached entry expiry=%v ok=%v", e.exp, ok)
	}
}

// TestTileCacheHonoursNoStore checks that a `no-store` upstream answer is not
// retained: policy compliance, not just politeness.
func TestTileCacheHonoursNoStore(t *testing.T) {
	if ttl := tileTTLFromHeaders(http.Header{"Cache-Control": {"no-store"}}, osmDefaultTTL); ttl != 0 {
		t.Fatalf("no-store ttl=%v", ttl)
	}
	if ttl := tileTTLFromHeaders(http.Header{}, osmDefaultTTL); ttl != osmDefaultTTL {
		t.Fatalf("default ttl=%v", ttl)
	}
	if ttl := tileTTLFromHeaders(http.Header{"Cache-Control": {"max-age=999999999"}}, osmDefaultTTL); ttl != tileCacheMaxTTL {
		t.Fatalf("clamped ttl=%v", ttl)
	}
}

func TestMapTileCacheCaps(t *testing.T) {
	a := stubService(t)
	big := make([]byte, 512<<10)
	for i := 0; i < 40; i++ {
		a.tileCacheStore("k"+string(rune('a'+i%26))+string(rune('a'+i/26)), tileCacheEntry{data: big, ctype: "image/png", exp: time.Now().Add(time.Hour)})
	}
	a.tileMu.Lock()
	bytes, entries := a.tileBytes, len(a.tileOrder)
	a.tileMu.Unlock()
	if bytes > tileCacheMaxBytes || entries > tileCacheMaxEntries {
		t.Fatalf("cache exceeded its cap: %d bytes, %d entries", bytes, entries)
	}
	if entries == 0 {
		t.Fatal("cache evicted everything")
	}
}

func TestMapTileRateLimit(t *testing.T) {
	a := stubService(t)
	now := time.Now()
	for i := 0; i < mapTileRequestLimit; i++ {
		a.radarRequestTimes["osm"] = append(a.radarRequestTimes["osm"], now)
	}
	w := httptest.NewRecorder()
	a.handleMapTile(w, httptest.NewRequest(http.MethodGet, "/api/map/tile?z=6&x=16&y=24", nil))
	if w.Code != http.StatusTooManyRequests {
		t.Fatalf("status=%d body=%s", w.Code, w.Body.String())
	}
}

// TestMapTileCacheHitBypassesRateLimit: the request cap guards the UPSTREAM;
// a cached tile is served even when the cap is exhausted (FX109), while an
// uncached tile still gets the 429.
func TestMapTileCacheHitBypassesRateLimit(t *testing.T) {
	a := stubService(t)
	a.tileCacheStore(osmTileURL(6, 16, 24), tileCacheEntry{data: []byte("\x89PNG-cached"), ctype: "image/png", exp: time.Now().Add(time.Hour)})
	now := time.Now()
	for i := 0; i < mapTileRequestLimit; i++ {
		a.radarRequestTimes["osm"] = append(a.radarRequestTimes["osm"], now)
	}
	w := httptest.NewRecorder()
	a.handleMapTile(w, httptest.NewRequest(http.MethodGet, "/api/map/tile?z=6&x=16&y=24", nil))
	if w.Code != http.StatusOK || w.Body.String() != "\x89PNG-cached" {
		t.Fatalf("cached tile under an exhausted cap: status=%d body=%q", w.Code, w.Body.String())
	}
	if got := len(a.radarRequestTimes["osm"]); got != mapTileRequestLimit {
		t.Fatalf("a cache hit was charged to the upstream cap: %d", got)
	}
	w = httptest.NewRecorder()
	a.handleMapTile(w, httptest.NewRequest(http.MethodGet, "/api/map/tile?z=6&x=17&y=24", nil))
	if w.Code != http.StatusTooManyRequests {
		t.Fatalf("uncached tile under an exhausted cap: status=%d", w.Code)
	}
}

// TestMapTileBudgetCoversThreeViews: three ~40-tile views inside one minute
// (open + two zoom presets) all reach the upstream — radar's 90 refused the third.
func TestMapTileBudgetCoversThreeViews(t *testing.T) {
	a := stubService(t)
	for i := 0; i < 120; i++ {
		if !a.allowRequestN("osm", mapTileRequestLimit) {
			t.Fatalf("request %d of three map views was refused", i+1)
		}
	}
	if mapTileRequestLimit <= radarProxyRequestLimit {
		t.Fatalf("map budget %d must exceed the radar cap %d", mapTileRequestLimit, radarProxyRequestLimit)
	}
}

// TestRadarFramesIndexCachesForTTL: the index is fetched once per TTL window,
// shaped like 1.5.26's `radarRainViewerFrames` (path non-empty, time > 0), and
// exposed in the status `frames` shape the native client parses.
func TestRadarFramesIndexCachesForTTL(t *testing.T) {
	var calls atomic.Int64
	stub := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if ua := r.Header.Get("User-Agent"); ua != weatherOutboundUserAgent {
			t.Errorf("index User-Agent=%q", ua)
		}
		_ = json.NewEncoder(w).Encode(map[string]any{
			"host": "https://tilecache.rainviewer.test",
			"radar": map[string]any{"past": []map[string]any{
				{"path": "/v2/radar/1764000000", "time": 1764000000},
				{"path": "", "time": 1764000100},
				{"path": "/v2/radar/1764000200", "time": 1764000200},
				{"path": "/v2/radar/1764000300", "time": 0},
			}},
		})
	}))
	defer stub.Close()
	old := radarFrameIndexURL
	radarFrameIndexURL = stub.URL
	t.Cleanup(func() { radarFrameIndexURL = old })

	a := stubService(t)
	status := a.RadarStatusFrames(context.Background())
	frames, ok := status["frames"].([]map[string]any)
	if !ok || len(frames) != 2 {
		t.Fatalf("frames=%#v", status["frames"])
	}
	if frames[0]["time"] != int64(1764000000) || frames[0]["host"] != "https://tilecache.rainviewer.test" || frames[0]["path"] != "/v2/radar/1764000000" {
		t.Fatalf("frame[0]=%#v", frames[0])
	}
	// Second poll inside the TTL reuses the cache.
	_ = a.RadarStatusFrames(context.Background())
	if got := calls.Load(); got != 1 {
		t.Fatalf("index calls=%d, want 1", got)
	}
	// Age the cache past its TTL: the next poll refreshes.
	a.radarFrames.mu.Lock()
	a.radarFrames.at = time.Now().Add(-2 * radarFramesCacheTTL)
	a.radarFrames.mu.Unlock()
	_ = a.RadarStatusFrames(context.Background())
	if got := calls.Load(); got != 2 {
		t.Fatalf("index calls after TTL=%d, want 2", got)
	}
}

// TestRadarFrameTResolution: `t=now` is the newest past frame and an unknown
// timestamp is a 503, never a silent wrong frame.
func TestRadarFrameTResolution(t *testing.T) {
	var calls atomic.Int64
	stub := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		_ = json.NewEncoder(w).Encode(map[string]any{
			"host":  "https://tilecache.rainviewer.test",
			"radar": map[string]any{"past": []map[string]any{{"path": "/v2/radar/1764000000", "time": 1764000000}, {"path": "/v2/radar/1764000200", "time": 1764000200}}},
		})
	}))
	defer stub.Close()
	old := radarFrameIndexURL
	radarFrameIndexURL = stub.URL
	t.Cleanup(func() { radarFrameIndexURL = old })

	a := stubService(t)
	now, err := a.radarFrameForT(context.Background(), "now")
	if err != nil || now.Time != 1764000200 {
		t.Fatalf("t=now frame=%#v err=%v", now, err)
	}
	exact, err := a.radarFrameForT(context.Background(), "1764000000")
	if err != nil || exact.Time != 1764000000 {
		t.Fatalf("t=exact frame=%#v err=%v", exact, err)
	}
	if _, err := a.radarFrameForT(context.Background(), "1700000000"); err == nil {
		t.Fatal("unknown timestamp resolved to a frame")
	}
	if calls.Load() != 1 {
		t.Fatalf("index calls=%d, want 1 (all three resolve from one cached index)", calls.Load())
	}
}

// TestKeylessRadarTileProxiesRainViewer: the route dials the indexed frame's
// host+path in `radarRainViewerURL`'s exact shape and caches the tile.
func TestKeylessRadarTileProxiesRainViewer(t *testing.T) {
	var tileCalls atomic.Int64
	var tilePath atomic.Value
	oldAllowed := rainViewerHostAllowed
	rainViewerHostAllowed = func(string) bool { return true }
	t.Cleanup(func() { rainViewerHostAllowed = oldAllowed })

	tiles := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		tileCalls.Add(1)
		tilePath.Store(r.URL.Path)
		w.Header().Set("Content-Type", "image/png")
		w.Header().Set("Cache-Control", "max-age=90")
		_, _ = w.Write([]byte("\x89PNG-radar"))
	}))
	defer tiles.Close()
	index := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_ = json.NewEncoder(w).Encode(map[string]any{
			"host":  tiles.URL,
			"radar": map[string]any{"past": []map[string]any{{"path": "/v2/radar/1764000000", "time": 1764000000}}},
		})
	}))
	defer index.Close()
	oldIndex := radarFrameIndexURL
	radarFrameIndexURL = index.URL
	t.Cleanup(func() { radarFrameIndexURL = oldIndex })

	a := stubService(t)
	for i := 0; i < 2; i++ {
		w := httptest.NewRecorder()
		a.handleRadarTile(w, httptest.NewRequest(http.MethodGet, "/api/radar/tile?provider=rainviewer&z=6&x=16&y=24&t=1764000000", nil))
		if w.Code != http.StatusOK || w.Body.String() != "\x89PNG-radar" {
			t.Fatalf("request %d status=%d body=%q", i, w.Code, w.Body.String())
		}
	}
	if got := tileCalls.Load(); got != 1 {
		t.Fatalf("tile upstream calls=%d, want 1", got)
	}
	if got, _ := tilePath.Load().(string); got != "/v2/radar/1764000000/256/6/16/24/2/1_1.png" {
		t.Fatalf("upstream path=%q", got)
	}
}

// TestKeylessRadarTileNWS: the WMS route forwards exactly the URL 1.5.26's
// browser built (no key, no rewrite) and never touches a keyed provider.
func TestKeylessRadarTileNWS(t *testing.T) {
	var rawQuery atomic.Value
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		rawQuery.Store(r.URL.RawQuery)
		w.Header().Set("Content-Type", "image/png")
		_, _ = w.Write([]byte("\x89PNG-nws"))
	}))
	defer upstream.Close()
	old := nwsWMSBaseURL
	nwsWMSBaseURL = upstream.URL + "/geoserver/conus/conus_bref_qcd/ows"
	t.Cleanup(func() { nwsWMSBaseURL = old })

	a := stubService(t)
	w := httptest.NewRecorder()
	a.handleRadarTile(w, httptest.NewRequest(http.MethodGet, "/api/radar/tile?provider=nws&z=6&x=16&y=24&t=now", nil))
	if w.Code != http.StatusOK || w.Body.String() != "\x89PNG-nws" {
		t.Fatalf("status=%d body=%q", w.Code, w.Body.String())
	}
	want := strings.SplitN(nwsWMSTileURL(6, 16, 24), "?", 2)[1]
	if got, _ := rawQuery.Load().(string); got != want {
		t.Fatalf("upstream query\n got %q\nwant %q", got, want)
	}
}

// TestKeyedProviderBehaviourUnchanged: a keyless-only change must not open the
// keyed route or admit `custom_xyz`.
func TestKeyedProviderBehaviourUnchanged(t *testing.T) {
	a := stubService(t)
	for _, provider := range []string{"custom_xyz", "weatherbit", "tomorrow", "xweather", "nope"} {
		w := httptest.NewRecorder()
		a.handleRadarTile(w, httptest.NewRequest(http.MethodGet, "/api/radar/tile?provider="+provider+"&z=1&x=0&y=0", nil))
		if w.Code != http.StatusBadRequest {
			t.Fatalf("%s status=%d (no key configured must stay 400)", provider, w.Code)
		}
	}
}
