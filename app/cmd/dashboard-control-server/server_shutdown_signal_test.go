//go:build !windows

package main

import (
	"bufio"
	"context"
	"net"
	"net/http"
	"os"
	"os/signal"
	"syscall"
	"testing"
	"time"
)

// The unit stop that starts every update delivers SIGTERM. This variant drives
// the real signal (not just the context) through the same lifecycle function the
// process uses, so the signal registration and the drain are both exercised.
func TestServeHTTPUntilSignalRealSIGTERMExitsCleanly(t *testing.T) {
	ctx, stop := signal.NotifyContext(context.Background(), runtimeTerminationSignals()...)
	defer stop()

	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	a := newTodoTestApp(t)
	a.shutdownCh = make(chan struct{})
	srv := a.httpServer(listener.Addr().String())
	done := make(chan error, 1)
	go func() { done <- serveHTTPUntilSignal(ctx, srv, listener, serverShutdownGrace) }()

	base := "http://" + listener.Addr().String()
	streamResp, err := (&http.Client{}).Get(base + "/api/todo/stream")
	if err != nil {
		t.Fatalf("SSE connect: %v", err)
	}
	defer streamResp.Body.Close()
	reader := bufio.NewReader(streamResp.Body)
	if line, err := reader.ReadString('\n'); err != nil || line != "event: sync.state\n" {
		t.Fatalf("SSE first line = %q (err %v); want the sync.state preamble", line, err)
	}

	began := time.Now()
	if err := syscall.Kill(os.Getpid(), syscall.SIGTERM); err != nil {
		t.Fatalf("send SIGTERM: %v", err)
	}
	select {
	case err := <-done:
		if err != nil {
			t.Fatalf("SIGTERM shutdown returned %v; a planned stop must exit cleanly", err)
		}
		if elapsed := time.Since(began); elapsed > serverShutdownGrace+200*time.Millisecond {
			t.Fatalf("SIGTERM stop took %v; want <= %v", elapsed, serverShutdownGrace)
		}
	case <-time.After(serverShutdownGrace + 3*time.Second):
		t.Fatal("SIGTERM stop never returned")
	}
}
