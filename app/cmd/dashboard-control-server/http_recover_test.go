package main

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestRecoverHandlerTurnsHandlerPanicIntoJSONServerError(t *testing.T) {
	a := newTodoTestApp(t)
	handler := a.recoverHandler(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		panic("boom from a handler")
	}))
	recorder := httptest.NewRecorder()
	// If the panic escapes, this test fails loudly instead of the process dying.
	handler.ServeHTTP(recorder, httptest.NewRequest(http.MethodGet, "/api/todo/status", nil))

	if recorder.Code != http.StatusInternalServerError {
		t.Fatalf("status = %d; want 500", recorder.Code)
	}
	var body map[string]any
	if err := json.Unmarshal(recorder.Body.Bytes(), &body); err != nil {
		t.Fatalf("error body is not JSON: %q", recorder.Body.String())
	}
	if msg, _ := body["error"].(string); !strings.Contains(msg, "internal error") {
		t.Fatalf("error body = %q; want an internal error message", recorder.Body.String())
	}
	if got := recorder.Header().Get("Cache-Control"); !strings.Contains(got, "no-store") {
		t.Fatalf("Cache-Control = %q; want no-store on an error response", got)
	}
}

// A panic after the response has begun must not try to send a second status
// line or append a second body to a stream that is already on the wire.
func TestRecoverHandlerLeavesAStartedResponseAlone(t *testing.T) {
	a := newTodoTestApp(t)
	handler := a.recoverHandler(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusOK)
		_, _ = w.Write([]byte("first chunk"))
		panic("boom after the head")
	}))
	recorder := httptest.NewRecorder()
	handler.ServeHTTP(recorder, httptest.NewRequest(http.MethodGet, "/api/todo/status", nil))

	if recorder.Code != http.StatusOK {
		t.Fatalf("status = %d; want the original 200", recorder.Code)
	}
	if got := recorder.Body.String(); got != "first chunk" {
		t.Fatalf("body = %q; want the partial response untouched", got)
	}
}

// The wrapped response writer must keep the interfaces the long-lived stream
// handler relies on: http.Flusher for events and ResponseController for the
// write-deadline override.
func TestTrackedResponseWriterKeepsFlusherAndController(t *testing.T) {
	a := newTodoTestApp(t)
	var flushed bool
	var sawFlusher bool
	recorder := &flushRecorder{ResponseRecorder: httptest.NewRecorder()}
	recorder.flushed = &flushed
	handler := a.recoverHandler(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		_, sawFlusher = w.(http.Flusher)
		w.(http.Flusher).Flush()
		// http.ResponseController reaches the real writer through Unwrap; that
		// is what carries the To Do stream's SetWriteDeadline override.
		unwrapper, ok := w.(interface{ Unwrap() http.ResponseWriter })
		if !ok || unwrapper.Unwrap() != recorder {
			t.Errorf("wrapped writer does not unwrap to the real response writer")
		}
	}))
	handler.ServeHTTP(recorder, httptest.NewRequest(http.MethodGet, "/api/todo/stream", nil))

	if !sawFlusher {
		t.Fatal("wrapped writer does not satisfy http.Flusher")
	}
	if !flushed {
		t.Fatal("Flush through the wrapper did not reach the real writer")
	}
}

type flushRecorder struct {
	*httptest.ResponseRecorder
	flushed *bool
}

func (f *flushRecorder) Flush() {
	if f.flushed != nil {
		*f.flushed = true
	}
	f.ResponseRecorder.Flush()
}
