package platform

import (
	"os"
	"path/filepath"
	"testing"
)

func kioskTestService(t *testing.T, status, marker string) *Service {
	t.Helper()
	cache := t.TempDir()
	if status != "" {
		if err := os.WriteFile(filepath.Join(cache, "kiosk-runtime-status.json"), []byte(status), 0o644); err != nil {
			t.Fatalf("write status: %v", err)
		}
	}
	if marker != "" {
		if err := os.WriteFile(filepath.Join(cache, "kiosk-native-fallback"), []byte(marker), 0o644); err != nil {
			t.Fatalf("write marker: %v", err)
		}
	}
	return &Service{cacheDir: cache}
}

// A healthy 2.0.0 device runs the native kiosk; Control must say so instead of
// implying a browser is on the glass.
func TestKioskRuntimeReportsNativeKiosk(t *testing.T) {
	svc := kioskTestService(t, `{"runtime":"native","source":"config","state":"presenting","reason":"","pid":"4242","attempts":0,"binary":"/home/u/dashboard/bin/dashgo-kiosk","version":"2.0.0","updated":"2026-12-01T02:30:46-06:00"}`, "")
	got := svc.KioskRuntime()
	if !got.Present || got.Runtime != "native" || got.State != "presenting" || got.Pid != "4242" {
		t.Fatalf("native status was not read: %#v", got)
	}
	if got.Fallback {
		t.Fatalf("a native run must not be marked as a fallback: %#v", got)
	}
	if label := KioskDisplayLabel(got); label != "Native kiosk" {
		t.Fatalf("display label = %q, want %q", label, "Native kiosk")
	}
	payload := svc.KioskStatusForConsole()
	if payload["kioskRuntime"] != "native" || payload["kioskLabel"] != "Native kiosk" || payload["kioskFallback"] != false {
		t.Fatalf("console payload is wrong: %#v", payload)
	}
}

// A native start that has not painted yet is still native, and says which state it
// is in rather than looking broken.
func TestKioskRuntimeReportsNativeStartupState(t *testing.T) {
	svc := kioskTestService(t, `{"runtime":"native","state":"starting","pid":"99"}`, "")
	got := svc.KioskRuntime()
	if label := KioskDisplayLabel(got); label != "Native kiosk (starting)" {
		t.Fatalf("display label = %q, want %q", label, "Native kiosk (starting)")
	}
}

// The 3-strike failback: the launcher records runtime=web and why, and Control must
// surface that as a fallback (a warning), not as a healthy web device.
func TestKioskRuntimeReportsNativeFallback(t *testing.T) {
	svc := kioskTestService(t, `{"runtime":"web","source":"config-native-failed","state":"fallback","reason":"crash rc=1 strikes=3/3","attempts":3,"version":"2.0.0"}`, "")
	got := svc.KioskRuntime()
	if !got.Fallback || got.Attempts != 3 || got.Reason != "crash rc=1 strikes=3/3" {
		t.Fatalf("fallback status was not read: %#v", got)
	}
	if label := KioskDisplayLabel(got); label != "Web kiosk (native kiosk fell back)" {
		t.Fatalf("display label = %q, want the fallback wording", label)
	}
}

// A remembered-failure marker explains the display even when the status file is
// missing (a device that fell back before its first recorded launch).
func TestKioskRuntimeMarkerWithoutStatusIsAFallback(t *testing.T) {
	svc := kioskTestService(t, "", "reason=hang watchdog rc=137\nbinary=abc\n")
	got := svc.KioskRuntime()
	if !got.Fallback || got.Reason != "hang watchdog rc=137" {
		t.Fatalf("fallback marker was not read: %#v", got)
	}
	if label := KioskDisplayLabel(got); label != "Web kiosk (native kiosk fell back)" {
		t.Fatalf("display label = %q, want the fallback wording", label)
	}
}

// A plain web device (1.x, or an explicit kioskRuntime:"web") is healthy, not broken.
func TestKioskRuntimeReportsWebKiosk(t *testing.T) {
	svc := kioskTestService(t, `{"runtime":"web","source":"config","state":"web"}`, "")
	got := svc.KioskRuntime()
	if got.Fallback {
		t.Fatalf("a chosen web runtime is not a fallback: %#v", got)
	}
	if label := KioskDisplayLabel(got); label != "Web kiosk (surf)" {
		t.Fatalf("display label = %q, want %q", label, "Web kiosk (surf)")
	}
}

// No record, a malformed record, or an unknown runtime must read as "not recorded",
// never as a guessed runtime.
func TestKioskRuntimeWithoutAUsableRecord(t *testing.T) {
	for name, svc := range map[string]*Service{
		"absent":    kioskTestService(t, "", ""),
		"malformed": kioskTestService(t, "{not json", ""),
		"unknown":   kioskTestService(t, `{"runtime":"bogus","state":"presenting"}`, ""),
	} {
		got := svc.KioskRuntime()
		if label := KioskDisplayLabel(got); label != "Not recorded yet" {
			t.Fatalf("%s: display label = %q, want %q", name, label, "Not recorded yet")
		}
		if got.Fallback {
			t.Fatalf("%s: an unusable record must not claim a fallback: %#v", name, got)
		}
	}
}
