package todo

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"sync/atomic"
	"testing"
	"time"
)

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }

// A Graph call must travel through the package's one HTTP client, so the whole
// To Do surface shares a timeout and a transport policy instead of allocating a
// client inside the request path.
func TestTodoGraphResponseUsesTheSharedHTTPClient(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if got := r.Header.Get("Authorization"); got != "Bearer test-access" {
			t.Errorf("Authorization = %q", got)
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"value":[{"id":"list-1","displayName":"Tasks"}]}`))
	}))
	defer server.Close()

	previousURL, previousTransport := todoGraphBaseURL, todoGraphHTTPClient.Transport
	todoGraphBaseURL = server.URL
	var hits atomic.Int32
	todoGraphHTTPClient.Transport = roundTripFunc(func(r *http.Request) (*http.Response, error) {
		hits.Add(1)
		return http.DefaultTransport.RoundTrip(r)
	})
	t.Cleanup(func() {
		todoGraphBaseURL = previousURL
		todoGraphHTTPClient.Transport = previousTransport
	})

	tokenFile := filepath.Join(t.TempDir(), "token.json")
	store := todoTokenStore{
		AccessToken:     "test-access",
		RefreshToken:    "test-refresh",
		AccessExpiresAt: time.Now().Add(time.Hour).UnixMilli(),
	}
	raw, err := json.Marshal(store)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(tokenFile, raw, 0600); err != nil {
		t.Fatal(err)
	}

	a := &Service{todoTokenFile: tokenFile}
	payload, meta, err := a.todoGraphResponse(context.Background(), http.MethodGet, "/me/todo/lists", nil)
	if err != nil {
		t.Fatalf("todoGraphResponse: %v", err)
	}
	if meta.Status != http.StatusOK {
		t.Fatalf("status = %d; want 200", meta.Status)
	}
	if hits.Load() != 1 {
		t.Fatalf("Graph request bypassed the shared client: transport hits = %d, want 1", hits.Load())
	}
	if payload == nil {
		t.Fatal("todoGraphResponse returned no payload")
	}
}
