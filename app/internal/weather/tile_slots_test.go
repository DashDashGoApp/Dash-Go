package weather

import (
	"context"
	"net/http"
	"net/http/httptest"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

// The OSM tile usage policy allows at most two download connections: however
// many kiosk requests miss the cache at once, no more than two upstream tile
// fetches may be in flight.
func TestUpstreamTileConcurrencyCappedAtTwo(t *testing.T) {
	var inFlight, peak int32
	release := make(chan struct{})
	up := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		n := atomic.AddInt32(&inFlight, 1)
		for {
			p := atomic.LoadInt32(&peak)
			if n <= p || atomic.CompareAndSwapInt32(&peak, p, n) {
				break
			}
		}
		<-release
		atomic.AddInt32(&inFlight, -1)
		w.Header().Set("Content-Type", "image/png")
		_, _ = w.Write([]byte("png"))
	}))
	defer up.Close()
	s := &Service{}
	var wg sync.WaitGroup
	for i := 0; i < 6; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			_, _, _ = s.upstreamTile(context.Background(), up.URL, "test-ua", "", time.Minute)
		}()
	}
	time.Sleep(300 * time.Millisecond)
	if got := atomic.LoadInt32(&inFlight); got != 2 {
		t.Fatalf("in-flight upstream fetches = %d, want exactly 2 while blocked", got)
	}
	close(release)
	wg.Wait()
	if p := atomic.LoadInt32(&peak); p > 2 {
		t.Fatalf("peak concurrent upstream fetches = %d, want <= 2", p)
	}
}
