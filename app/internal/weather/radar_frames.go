package weather

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strconv"
	"strings"
	"sync"
	"time"
)

// radarFrameIndexURL is `radarRainViewerFrames`'s
// `https://api.rainviewer.com/public/weather-maps.json` (v1.5.26
// app/ui/js/radar-overlay.js:178). It is a variable only so tests can dial an
// httptest server; production always talks to RainViewer.
var radarFrameIndexURL = "https://api.rainviewer.com/public/weather-maps.json"

const (
	// radarFramesCacheTTL matches RainViewer's own ten-minute publish cadence
	// with room to spare: one index request per five minutes per device, not one
	// per overlay open (1.5.26 fetched it `cache:"no-store"` on every open).
	radarFramesCacheTTL = 5 * time.Minute
	// radarFramesRetryTTL keeps a failed index from being retried on every
	// status poll without pinning an empty timeline for a whole refresh window.
	radarFramesRetryTTL = 30 * time.Second
	// radarFrameIndexDeadline bounds the one index request well inside the
	// control server's write timeout.
	radarFrameIndexDeadline = 6 * time.Second
	radarFrameIndexMaxBytes = 1 << 20
)

// radarFrame is one RainViewer `radar.past[]` item after 1.5.26's filter
// (`radar-overlay.js:178`: `path` non-empty, `time > 0`), carrying the shared
// `host` so a tile URL is `host+path+"/256/z/x/y/2/1_1.png"`.
type radarFrame struct {
	Time int64  `json:"time"`
	Host string `json:"host"`
	Path string `json:"path"`
}

// radarFramesCache holds the last index answer for one Service. A successful
// answer is reused for radarFramesCacheTTL, a failure for radarFramesRetryTTL.
type radarFramesCache struct {
	mu     sync.Mutex
	at     time.Time
	ttl    time.Duration
	frames []radarFrame
}

// radarFramesIndex returns the cached index, fetching it at most once per TTL.
// An error is reported only when there is no cached answer at all; a stale
// answer is served while the next fetch is attempted, so a flaky uplink does
// not blank the timeline an operator is already looking at.
func (s *Service) radarFramesIndex(ctx context.Context) []radarFrame {
	now := time.Now()
	s.radarFrames.mu.Lock()
	fresh := !s.radarFrames.at.IsZero() && now.Sub(s.radarFrames.at) < s.radarFrames.ttl
	cached := append([]radarFrame(nil), s.radarFrames.frames...)
	s.radarFrames.mu.Unlock()
	if fresh {
		return cached
	}
	frames, err := s.fetchRadarFrames(ctx)
	ttl := radarFramesCacheTTL
	if err != nil {
		frames = nil
		ttl = radarFramesRetryTTL
	}
	s.radarFrames.mu.Lock()
	s.radarFrames.at = now
	s.radarFrames.ttl = ttl
	if len(frames) > 0 {
		s.radarFrames.frames = append([]radarFrame(nil), frames...)
		cached = append([]radarFrame(nil), frames...)
	}
	s.radarFrames.mu.Unlock()
	return cached
}

// fetchRadarFrames issues the one index request and applies 1.5.26's shaping:
// `{host, radar:{past:[{path,time}]}}` → `[{time,host,path}]`, dropping any
// frame without a path or a positive time. `host` is required; without it no
// tile URL can be built, which is 1.5.26's own "no usable radar frames" error.
func (s *Service) fetchRadarFrames(ctx context.Context) ([]radarFrame, error) {
	if !s.networkLikelyAvailable() {
		return nil, fmt.Errorf("no network")
	}
	if !s.radarAllowRequest("rainviewer-frames") {
		return nil, fmt.Errorf("request limit reached")
	}
	ctx, cancel := context.WithTimeout(ctx, radarFrameIndexDeadline)
	defer cancel()
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, radarFrameIndexURL, nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("User-Agent", weatherOutboundUserAgent)
	req.Header.Set("Accept", "application/json")
	resp, err := radarHTTPClient.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	if resp.StatusCode < 200 || resp.StatusCode > 299 {
		return nil, fmt.Errorf("frame index returned HTTP %d", resp.StatusCode)
	}
	body, err := io.ReadAll(io.LimitReader(resp.Body, radarFrameIndexMaxBytes))
	if err != nil {
		return nil, err
	}
	var doc struct {
		Host  string `json:"host"`
		Radar struct {
			Past []struct {
				Path string `json:"path"`
				Time int64  `json:"time"`
			} `json:"past"`
		} `json:"radar"`
	}
	if err := json.Unmarshal(body, &doc); err != nil {
		return nil, fmt.Errorf("frame index is not JSON")
	}
	host := doc.Host
	if host == "" {
		return nil, fmt.Errorf("frame index carried no host")
	}
	frames := make([]radarFrame, 0, len(doc.Radar.Past))
	for _, item := range doc.Radar.Past {
		if item.Path == "" || item.Time <= 0 {
			continue
		}
		frames = append(frames, radarFrame{Time: item.Time, Host: host, Path: item.Path})
	}
	if len(frames) == 0 {
		return nil, fmt.Errorf("frame index carried no usable frames")
	}
	return frames, nil
}

// radarFramesPayload is the `/api/radar/status` `frames` array in exactly the
// shape the native F20 client parses (`app/kiosk/src/data/radar.rs`
// `status_from_json`: `time`, `host`, `path`).
func (s *Service) radarFramesPayload(ctx context.Context) []map[string]any {
	frames := s.radarFramesIndex(ctx)
	out := make([]map[string]any, 0, len(frames))
	for _, f := range frames {
		out = append(out, map[string]any{"time": f.Time, "host": f.Host, "path": f.Path})
	}
	return out
}

// radarFrameForT resolves `/api/radar/tile`'s `t` to one indexed frame:
// `""`/`now` is the newest past frame (`radar-overlay.js:116` sends
// `String((frame && frame.time) || "now")`), anything else is an exact
// timestamp match.
func (s *Service) radarFrameForT(ctx context.Context, t string) (radarFrame, error) {
	frames := s.radarFramesIndex(ctx)
	if len(frames) == 0 {
		return radarFrame{}, fmt.Errorf("radar frame index unavailable")
	}
	t = strings.ToLower(strings.TrimSpace(t))
	if t == "" || t == "now" {
		return frames[len(frames)-1], nil
	}
	secs, err := strconv.ParseInt(t, 10, 64)
	if err != nil {
		return radarFrame{}, fmt.Errorf("invalid radar frame time")
	}
	for i := len(frames) - 1; i >= 0; i-- {
		if frames[i].Time == secs {
			return frames[i], nil
		}
	}
	return radarFrame{}, fmt.Errorf("no radar frame for that timestamp")
}
