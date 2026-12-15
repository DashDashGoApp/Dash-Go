package main

import (
	"context"
	"errors"
	"log"
	"net"
	"net/http"
	"time"
)

// serverShutdownGrace bounds a planned stop (update, restart, unit stop). The
// device runs this server on a Pi Zero 2 W inside a unit stop window, so the
// drain never waits longer than this before force-closing whatever is left:
// a long-lived stream, a slow client, or a handler still mid-flight.
const serverShutdownGrace = 2 * time.Second

// serveHTTPUntilSignal owns only process-level server lifecycle. Requests keep
// their ordinary handler deadlines; a SIGTERM/SIGINT starts a bounded graceful
// shutdown so systemd update/restart work can drain in-flight responses.
func serveHTTPUntilSignal(ctx context.Context, srv *http.Server, listener net.Listener, shutdownTimeout time.Duration) error {
	if srv == nil {
		return errors.New("dashboard HTTP server is nil")
	}
	if listener == nil {
		return errors.New("dashboard HTTP listener is nil")
	}
	// A caller may ask for a shorter drain, never a longer one: the unit stop
	// budget is the ceiling for a planned stop.
	if shutdownTimeout <= 0 || shutdownTimeout > serverShutdownGrace {
		shutdownTimeout = serverShutdownGrace
	}

	errCh := make(chan error, 1)
	go func() { errCh <- srv.Serve(listener) }()

	select {
	case err := <-errCh:
		if err == nil || errors.Is(err, http.ErrServerClosed) {
			return nil
		}
		return err
	case <-ctx.Done():
		// A planned stop always reports success. An expired drain window is an
		// ordinary restart condition, never a fault: the historical
		// "context deadline exceeded -> status=1/FAILURE" unit restart must not
		// be reachable from this path.
		drainServer(srv, errCh, shutdownTimeout)
		return nil
	}
}

// drainServer stops accepting, lets in-flight requests finish inside the grace
// window, then force-closes whatever is left. Waiting on Serve's own report is
// bounded too, so nothing on this path can hang a planned stop.
func drainServer(srv *http.Server, serveErr <-chan error, grace time.Duration) {
	shutdownCtx, cancel := context.WithTimeout(context.Background(), grace)
	defer cancel()
	if err := srv.Shutdown(shutdownCtx); err != nil {
		log.Printf("dashboard shutdown drain window (%v) elapsed; force-closing remaining connections", grace)
		_ = srv.Close()
	}
	select {
	case err := <-serveErr:
		if err != nil && !errors.Is(err, http.ErrServerClosed) {
			log.Printf("dashboard server stopped with %v during a planned stop", err)
		}
	case <-time.After(grace):
		log.Printf("dashboard server did not confirm its stop within %v; exiting anyway", grace)
	}
}

// beginShutdown releases long-lived streams so a planned stop drains promptly
// instead of waiting out the full shutdown grace period. Safe to call twice.
func (a *app) beginShutdown() {
	a.shutdownOnce.Do(func() {
		if a.shutdownCh != nil {
			close(a.shutdownCh)
		}
	})
}
