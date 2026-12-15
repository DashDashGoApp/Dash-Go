package weather

import (
	"context"
	"fmt"
	"io"
	"net/http"
	"strconv"
	"strings"
	"time"
)

// tileCacheLookup returns an unexpired entry and drops one that is not.
// Callers hold no lock; the whole cache lives behind tileMu.
func (s *Service) tileCacheLookup(key string) (tileCacheEntry, bool) {
	s.tileMu.Lock()
	defer s.tileMu.Unlock()
	e, ok := s.tiles[key]
	if !ok {
		return tileCacheEntry{}, false
	}
	if !time.Now().Before(e.exp) {
		s.tileCacheDropLocked(key)
		return tileCacheEntry{}, false
	}
	return e, true
}

func (s *Service) tileCacheDropLocked(key string) {
	e, ok := s.tiles[key]
	if !ok {
		return
	}
	delete(s.tiles, key)
	s.tileBytes -= len(e.data)
	for i, k := range s.tileOrder {
		if k == key {
			s.tileOrder = append(s.tileOrder[:i], s.tileOrder[i+1:]...)
			break
		}
	}
}

// tileCacheStore keeps both caps: the byte budget is the real one on a Pi
// Zero 2 W, the entry count bounds the slice bookkeeping.
func (s *Service) tileCacheStore(key string, e tileCacheEntry) {
	if len(e.data) == 0 || len(e.data) > tileCacheMaxBytes {
		return
	}
	s.tileMu.Lock()
	defer s.tileMu.Unlock()
	if s.tiles == nil {
		s.tiles = map[string]tileCacheEntry{}
	}
	s.tileCacheDropLocked(key)
	s.tiles[key] = e
	s.tileOrder = append(s.tileOrder, key)
	s.tileBytes += len(e.data)
	for s.tileBytes > tileCacheMaxBytes || len(s.tileOrder) > tileCacheMaxEntries {
		if len(s.tileOrder) == 0 {
			break
		}
		s.tileCacheDropLocked(s.tileOrder[0])
	}
}

// tileTTLFromHeaders honours the upstream Cache-Control. `no-store` means we
// must not keep the tile at all (0); everything else is clamped into the
// cache's own bounds so a lying header cannot pin a tile forever or make a
// cache useless.
func tileTTLFromHeaders(h http.Header, def time.Duration) time.Duration {
	raw := strings.ToLower(h.Get("Cache-Control"))
	if strings.Contains(raw, "no-store") {
		return 0
	}
	ttl := def
	for _, part := range strings.Split(raw, ",") {
		part = strings.TrimSpace(part)
		if rest, ok := strings.CutPrefix(part, "max-age="); ok {
			if secs, err := strconv.Atoi(strings.TrimSpace(rest)); err == nil {
				ttl = time.Duration(secs) * time.Second
			}
		}
	}
	if ttl > tileCacheMaxTTL {
		ttl = tileCacheMaxTTL
	}
	if ttl < tileCacheMinTTL {
		ttl = tileCacheMinTTL
	}
	return ttl
}

// tileUpstreamSlots caps concurrent upstream tile downloads at 2 (the OSM tile
// usage policy's connection limit; applied to every tile host for simplicity).
var tileUpstreamSlots = make(chan struct{}, 2)

// upstreamTile is one bounded tile fetch: shared client, shared deadline, the
// caller's User-Agent, and no redirects off the pinned host.
func (s *Service) upstreamTile(ctx context.Context, target, userAgent, backoffName string, defTTL time.Duration) (tileCacheEntry, time.Duration, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, target, nil)
	if err != nil {
		return tileCacheEntry{}, 0, fmt.Errorf("could not make tile request")
	}
	req.Header.Set("User-Agent", userAgent)
	req.Header.Set("Accept", "image/png,image/*;q=0.9")
	ctx, cancel := context.WithTimeout(ctx, tileRequestDeadline)
	defer cancel()
	select {
	case tileUpstreamSlots <- struct{}{}:
		defer func() { <-tileUpstreamSlots }()
	case <-ctx.Done():
		return tileCacheEntry{}, 0, ctx.Err()
	}
	resp, err := radarHTTPClient.Do(req.Clone(ctx))
	if err != nil {
		if backoffName != "" {
			s.noteProviderBackoff(backoffName, err)
		}
		return tileCacheEntry{}, 0, err
	}
	defer resp.Body.Close()
	if resp.StatusCode < 200 || resp.StatusCode > 299 {
		err = fmt.Errorf("upstream returned HTTP %d", resp.StatusCode)
		if backoffName != "" {
			s.noteProviderBackoff(backoffName, err)
		}
		return tileCacheEntry{}, 0, err
	}
	ctype := strings.TrimSpace(resp.Header.Get("Content-Type"))
	if !strings.HasPrefix(strings.ToLower(ctype), "image/") {
		ctype = "image/png"
	}
	b, err := io.ReadAll(io.LimitReader(resp.Body, tileMaxBytes))
	if err != nil || len(b) == 0 {
		if err == nil {
			err = fmt.Errorf("empty tile response")
		}
		if backoffName != "" {
			s.noteProviderBackoff(backoffName, err)
		}
		return tileCacheEntry{}, 0, err
	}
	if backoffName != "" {
		s.clearProviderBackoff(backoffName)
	}
	ttl := tileTTLFromHeaders(resp.Header, defTTL)
	return tileCacheEntry{data: b, ctype: ctype, exp: time.Now().Add(ttl)}, ttl, nil
}

// serveTile answers one raster tile: bounded cache first, then exactly one
// upstream request. Nothing here prefetches — the kiosk's 3x3 window is the
// only fan-out, and the cache is what keeps a re-open from repeating it.
func (s *Service) serveTile(w http.ResponseWriter, r *http.Request, target, userAgent, backoffName string, defTTL time.Duration, missing string) {
	if e, ok := s.tileCacheLookup(target); ok {
		writeTile(w, e)
		return
	}
	e, ttl, err := s.upstreamTile(r.Context(), target, userAgent, backoffName, defTTL)
	if err != nil {
		s.err(w, missing, http.StatusBadGateway)
		return
	}
	if ttl > 0 {
		s.tileCacheStore(target, e)
	}
	writeTile(w, e)
}
