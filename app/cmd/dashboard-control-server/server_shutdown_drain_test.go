package main

import (
	"bufio"
	"context"
	"io"
	"net"
	"net/http"
	"sync/atomic"
	"testing"
	"time"
)

// maxPlannedStop is this chunk's gate for a planned stop: a SIGTERM drain must
// finish inside it. It is deliberately independent of serverShutdownGrace so a
// raised grace window cannot move the goalposts.
const maxPlannedStop = 2 * time.Second

// requestCounter observes handler entry, so a test can wait until a connection
// is genuinely parked inside a handler instead of sleeping and hoping.
type requestCounter struct {
	n atomic.Int32
	h http.Handler
}

func (c *requestCounter) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	c.n.Add(1)
	c.h.ServeHTTP(w, r)
}

func (c *requestCounter) count() int { return int(c.n.Load()) }

func waitForRequests(t *testing.T, c *requestCounter, want int) {
	t.Helper()
	deadline := time.Now().Add(2 * time.Second)
	for c.count() < want {
		if time.Now().After(deadline) {
			t.Fatalf("only %d request(s) reached the server, want %d", c.count(), want)
		}
		time.Sleep(2 * time.Millisecond)
	}
}

// The device update path holds three conversations at once when systemd stops
// the unit: the kiosk's SSE stream, an idle keep-alive connection, and whatever
// request happened to be in flight. A planned stop must end all three inside the
// bounded grace window and report success — an error return here is what systemd
// recorded as status=1/FAILURE, and the full grace period is the ~8 s (and
// historical multi-second) stall this bounds.
func TestServeHTTPUntilSignalDrainsSSEKeepAliveAndInflightWithinGrace(t *testing.T) {
	if serverShutdownGrace > maxPlannedStop {
		t.Fatalf("serverShutdownGrace = %v; a planned stop must be bounded at %v", serverShutdownGrace, maxPlannedStop)
	}
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	a := newTodoTestApp(t)
	a.shutdownCh = make(chan struct{})
	srv := a.httpServer(listener.Addr().String())
	counter := &requestCounter{h: srv.Handler}
	srv.Handler = counter

	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	done := make(chan error, 1)
	go func() { done <- serveHTTPUntilSignal(ctx, srv, listener, serverShutdownGrace) }()

	base := "http://" + listener.Addr().String()

	// 1. The kiosk's long-lived SSE stream: held open for the whole stop.
	streamResp, err := (&http.Client{}).Get(base + "/api/todo/stream")
	if err != nil {
		t.Fatalf("SSE connect: %v", err)
	}
	defer streamResp.Body.Close()
	reader := bufio.NewReader(streamResp.Body)
	if line, err := reader.ReadString('\n'); err != nil || line != "event: sync.state\n" {
		t.Fatalf("SSE first line = %q (err %v); want the sync.state preamble", line, err)
	}
	streamEnded := make(chan struct{})
	go func() {
		defer close(streamEnded)
		_, _ = io.Copy(io.Discard, reader)
	}()

	// 2. A plain keep-alive connection, idle by the time the stop arrives.
	keepAlive := &http.Client{Transport: &http.Transport{MaxIdleConnsPerHost: 1}}
	resp, err := keepAlive.Get(base + "/api/version")
	if err != nil {
		t.Fatalf("keep-alive request: %v", err)
	}
	_, _ = io.Copy(io.Discard, resp.Body)
	_ = resp.Body.Close()

	// 3. A request still in flight: announced body that never completes, so the
	// handler cannot finish on its own before the grace window.
	body, bodyWriter := io.Pipe()
	defer bodyWriter.Close()
	inflightDone := make(chan struct{})
	go func() {
		defer close(inflightDone)
		request, reqErr := http.NewRequest(http.MethodPost, base+"/api/todo/add", body)
		if reqErr != nil {
			return
		}
		request.ContentLength = 64
		if res, doErr := (&http.Client{}).Do(request); doErr == nil {
			_, _ = io.Copy(io.Discard, res.Body)
			_ = res.Body.Close()
		}
	}()
	waitForRequests(t, counter, 3)

	began := time.Now()
	cancel()
	select {
	case err := <-done:
		elapsed := time.Since(began)
		if err != nil {
			t.Fatalf("planned stop returned %v; SIGTERM must exit cleanly", err)
		}
		if elapsed > maxPlannedStop+200*time.Millisecond {
			t.Fatalf("planned stop took %v with a stream, a keep-alive and an in-flight request; want <= %v", elapsed, maxPlannedStop)
		}
	case <-time.After(serverShutdownGrace + 3*time.Second):
		t.Fatalf("planned stop never returned")
	}
	select {
	case <-streamEnded:
	case <-time.After(time.Second):
		t.Fatal("SSE stream did not close when the server drained")
	}
	bodyWriter.Close()
	select {
	case <-inflightDone:
	case <-time.After(2 * time.Second):
		t.Fatal("force-closed in-flight request never returned to its client")
	}
}
