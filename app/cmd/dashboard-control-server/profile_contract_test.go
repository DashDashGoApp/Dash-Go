package main

import (
	"net/http"
	"net/http/httptest"
	"os"
	"testing"
)

func postProfile(t *testing.T, a *app, body string) *httptest.ResponseRecorder {
	t.Helper()
	rec := httptest.NewRecorder()
	a.handle(rec, postJSONRequest("/api/profile", []byte(body)))
	return rec
}

// The web fallback saves the seven value keys through /api/profile; that path
// must keep persisting values while never persisting a tier name.
func TestProfileSetKeepsFallbackSavePathAndDropsTierName(t *testing.T) {
	a := testProfileApp(t)
	if rec := postProfile(t, a, `{"set":{"weeksBelow":9,"rowHeight":222,"showInteractiveMaps":true}}`); rec.Code != http.StatusOK {
		t.Fatalf("set status=%d body=%s", rec.Code, rec.Body.String())
	}
	saved := readJSONMap(t, a.settingsFile)
	if saved["weeksBelow"] != float64(9) || saved["rowHeight"] != float64(222) || saved["showInteractiveMaps"] != true {
		t.Fatalf("fallback values were not persisted: %#v", saved)
	}
	if _, present := saved["profile"]; present {
		t.Fatalf("/api/profile set persisted a tier name: %#v", saved["profile"])
	}
}

// The fallback's preset buttons still post profile+applyDefaults. The server
// answers with values only so the unchanged page keeps working.
func TestProfilePresetApplyWritesValuesOnly(t *testing.T) {
	a := testProfileApp(t)
	rec := postProfile(t, a, `{"profile":"lite","applyDefaults":true}`)
	if rec.Code != http.StatusOK {
		t.Fatalf("preset status=%d body=%s", rec.Code, rec.Body.String())
	}
	saved := readJSONMap(t, a.settingsFile)
	if saved["weeksBelow"] != float64(8) || saved["rowHeight"] != float64(205) {
		t.Fatalf("preset values not applied: %#v", saved)
	}
	if _, present := saved["profile"]; present {
		t.Fatalf("preset apply persisted a tier name: %#v", saved["profile"])
	}
}

func TestProfileRejectsUnknownPresetAndUnconfirmedDefaults(t *testing.T) {
	a := testProfileApp(t)
	if rec := postProfile(t, a, `{"profile":"maximum-ultra","applyDefaults":true}`); rec.Code != http.StatusBadRequest {
		t.Fatalf("unknown preset status=%d", rec.Code)
	}
	if rec := postProfile(t, a, `{"profile":"lite"}`); rec.Code != http.StatusBadRequest {
		t.Fatalf("unconfirmed defaults status=%d", rec.Code)
	}
}

// /api/settings is the native kiosk's save path. A body carrying the retired
// name must be accepted and stored without it.
func TestSettingsWriteIgnoresRetiredProfileName(t *testing.T) {
	a := testProfileApp(t)
	rec := httptest.NewRecorder()
	a.handle(rec, postJSONRequest("/api/settings", []byte(`{"profile":"enhanced","rowHeight":215}`)))
	if rec.Code != http.StatusOK {
		t.Fatalf("settings status=%d body=%s", rec.Code, rec.Body.String())
	}
	saved := readJSONMap(t, a.settingsFile)
	if saved["rowHeight"] != float64(215) {
		t.Fatalf("rowHeight not saved: %#v", saved)
	}
	if _, present := saved["profile"]; present {
		t.Fatalf("/api/settings persisted a tier name: %#v", saved["profile"])
	}
}

// A hand-edited 1.5.26 value of "custom" was rejected by the old validator and
// silently reverted the whole file. It is now tolerated and dropped.
func TestRetiredCustomProfileNameNoLongerInvalidatesSettings(t *testing.T) {
	a := testProfileApp(t)
	if err := os.WriteFile(a.settingsFile, []byte(`{"profile":"custom","agendaDays":12}`), 0644); err != nil {
		t.Fatal(err)
	}
	a.ensureSettingsSafeAtBoot()
	restored := readJSONMap(t, a.settingsFile)
	if restored["agendaDays"] != float64(12) {
		t.Fatalf("hand-edited values were lost: %#v", restored)
	}
	if _, present := restored["profile"]; present {
		t.Fatalf("boot kept the retired name: %#v", restored["profile"])
	}
	if marker := readHealthFile(a.configRevertFile()); marker["state"] == "reverted" {
		t.Fatalf("a retired name must not force a last-good revert: %#v", marker)
	}
}
