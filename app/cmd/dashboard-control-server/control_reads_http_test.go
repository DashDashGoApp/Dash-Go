package main

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
)

// Every address the kiosk's Dashboard Control tests read from must exist on the real server. A
// fixture that answered for a missing route hid a Location page that could never load.
func TestEveryControlReadIsARealRoute(t *testing.T) {
	// The release builder tests the server without the kiosk crate; the source gate has both. Only a
	// missing crate skips: a crate without the fixture still fails.
	if _, err := os.Stat("../../kiosk/Cargo.toml"); os.IsNotExist(err) {
		t.Skip("the kiosk crate is not in this tree")
	}
	raw, err := os.ReadFile("../../kiosk/tests/fixtures/control_routes.json")
	if err != nil {
		t.Fatal(err)
	}
	routes := map[string]any{}
	if err := json.Unmarshal(raw, &routes); err != nil {
		t.Fatal(err)
	}
	a := testProfileApp(t)
	checked := 0
	for path := range routes {
		// These two reach for the network or are served as a plain file.
		if !strings.HasPrefix(path, "/api/") || path == "/api/weather" {
			continue
		}
		response := httptest.NewRecorder()
		request := httptest.NewRequest(http.MethodGet, "http://127.0.0.1"+path, nil)
		request.RemoteAddr = "127.0.0.1:12345"
		a.handle(response, request)
		if response.Code == http.StatusNotFound {
			t.Errorf("GET %s: the server has no such route", path)
		}
		checked++
	}
	if checked < 20 {
		t.Fatalf("only %d routes checked", checked)
	}
}

func TestLocationReadReturnsTheSavedPlaceBehindThePIN(t *testing.T) {
	a := testProfileApp(t)
	if err := os.WriteFile(a.configLocal, []byte("window.DASHBOARD_CONFIG = {\n  lat: 0,\n  lon: 0,\n  locationName: \"\",\n};\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := writeConfigLocation(a.configLocal, 12.5, -45.25, "Sample Town"); err != nil {
		t.Fatal(err)
	}
	get := func(token string) *httptest.ResponseRecorder {
		request := httptest.NewRequest(http.MethodGet, "http://127.0.0.1/api/location", nil)
		request.RemoteAddr = "127.0.0.1:12345"
		request.Header.Set("X-Dashboard-Token", token)
		response := httptest.NewRecorder()
		a.handle(response, request)
		return response
	}
	var got struct {
		Lat, Lon float64
		City     string
	}
	if err := json.Unmarshal(get("").Body.Bytes(), &got); err != nil {
		t.Fatal(err)
	}
	if got.Lat != 12.5 || got.Lon != -45.25 || got.City != "Sample Town" {
		t.Fatalf("location = %+v", got)
	}
	if _, err := a.setPin("2468", "60"); err != nil {
		t.Fatal(err)
	}
	if code := get("").Code; code != http.StatusUnauthorized {
		t.Fatalf("a locked dashboard gave out its location: %d", code)
	}
	if code := get(a.issueToken()).Code; code != http.StatusOK {
		t.Fatalf("unlocked read = %d", code)
	}
}
