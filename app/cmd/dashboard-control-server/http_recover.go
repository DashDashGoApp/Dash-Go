package main

import (
	"log"
	"net/http"
	"runtime/debug"
)

// recoverHandler turns a handler panic into a logged 500. net/http already keeps
// the process alive, but the client only sees a dropped connection, so one bad
// request blanks part of the kiosk with no diagnosis. A JSON error body lets the
// dashboard report the failure and stay usable, and the stack lands in the unit
// log where an update or support pass can read it.
func (a *app) recoverHandler(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		tracked := &trackedResponseWriter{ResponseWriter: w}
		defer func() {
			recovered := recover()
			if recovered == nil {
				return
			}
			if recovered == http.ErrAbortHandler {
				// The standard library's own abort signal: keep its contract.
				panic(recovered)
			}
			log.Printf("dashboard handler panic on %s %s: %v\n%s", r.Method, r.URL.Path, recovered, debug.Stack())
			if tracked.wroteHeader {
				// The head is already on the wire; a second status line cannot
				// be sent, so just end the response.
				return
			}
			setNoStore(w)
			a.err(w, "internal error", http.StatusInternalServerError)
		}()
		next.ServeHTTP(tracked, r)
	})
}

// trackedResponseWriter records whether a response has begun, so a panic after
// the head is written does not attempt a second one.
type trackedResponseWriter struct {
	http.ResponseWriter
	wroteHeader bool
}

func (w *trackedResponseWriter) WriteHeader(code int) {
	w.wroteHeader = true
	w.ResponseWriter.WriteHeader(code)
}

func (w *trackedResponseWriter) Write(body []byte) (int, error) {
	w.wroteHeader = true
	return w.ResponseWriter.Write(body)
}

// Unwrap keeps http.ResponseController (the To Do stream's write-deadline
// override) and http.ResponseWriter's other optional interfaces reachable.
func (w *trackedResponseWriter) Unwrap() http.ResponseWriter { return w.ResponseWriter }

// Flush keeps the long-lived stream handler's http.Flusher assertion working
// through the wrapper.
func (w *trackedResponseWriter) Flush() {
	if flusher, ok := w.ResponseWriter.(http.Flusher); ok {
		flusher.Flush()
	}
}
