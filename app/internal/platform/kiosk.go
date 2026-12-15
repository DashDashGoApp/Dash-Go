package platform

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"

	"github.com/DashDashGoApp/Dash-Go/app/internal/jsonutil"
)

// KioskRuntimeSummary is the display the launcher actually started, as recorded in
// cache/kiosk-runtime-status.json by kiosk.sh (2.0.0+). The native Rust kiosk and the
// Surf/WebKit kiosk are two runtimes of one product, so Dashboard Control needs this
// to say which one is on the glass instead of assuming a browser is running.
// A missing or unreadable file is not an error: it only means no 2.0.0 launch has
// recorded anything yet (a 1.x install, or a device between install and first boot).
type KioskRuntimeSummary struct {
	Runtime  string // "native" | "web" | ""
	Source   string // why: "config", "config-native-failed", "default-auto", ...
	State    string // "starting" | "running" | "presenting" | "fallback" | "web" | ...
	Reason   string
	Pid      string
	Attempts int
	Version  string
	Updated  string
	Fallback bool // the native kiosk failed and the web runtime is carrying the display
	Present  bool // the status file was readable
}

// KioskRuntime reads the launcher's own runtime record. Read-only.
func (s *Service) KioskRuntime() KioskRuntimeSummary {
	out := KioskRuntimeSummary{}
	if raw, err := os.ReadFile(filepath.Join(s.cacheDir, "kiosk-runtime-status.json")); err == nil {
		var value map[string]any
		if json.Unmarshal(raw, &value) == nil {
			out.Present = true
			out.Runtime = strings.TrimSpace(jsonutil.TextValue(value["runtime"]))
			out.Source = strings.TrimSpace(jsonutil.TextValue(value["source"]))
			out.State = strings.TrimSpace(jsonutil.TextValue(value["state"]))
			out.Reason = strings.TrimSpace(jsonutil.TextValue(value["reason"]))
			out.Pid = strings.TrimSpace(jsonutil.TextValue(value["pid"]))
			out.Attempts = jsonutil.Int(value["attempts"], 0)
			out.Version = strings.TrimSpace(jsonutil.TextValue(value["version"]))
			out.Updated = strings.TrimSpace(jsonutil.TextValue(value["updated"]))
			out.Fallback = out.State == "fallback" || strings.Contains(out.Source, "native-failed")
		}
	}
	// The remembered-failure marker explains a fallback even before the next launch
	// rewrites the status file; it never overrides a recorded native run.
	if !out.Fallback && out.Runtime != "native" {
		if body, err := os.ReadFile(filepath.Join(s.cacheDir, "kiosk-native-fallback")); err == nil {
			for _, line := range strings.Split(string(body), "\n") {
				if reason := strings.TrimSpace(strings.TrimPrefix(line, "reason=")); strings.HasPrefix(line, "reason=") && reason != "" {
					out.Fallback = true
					if out.Reason == "" {
						out.Reason = reason
					}
					break
				}
			}
		}
	}
	return out
}

// KioskDisplayLabel is the one-line, plain-English display state Control shows an
// owner. It never invents a runtime: an unrecorded device says so.
func KioskDisplayLabel(k KioskRuntimeSummary) string {
	switch {
	case k.Runtime == "native":
		if k.State != "" && k.State != "presenting" {
			return "Native kiosk (" + k.State + ")"
		}
		return "Native kiosk"
	case k.Fallback:
		// The marker alone is enough: the native kiosk failed, so the display is web.
		return "Web kiosk (native kiosk fell back)"
	case k.Present && k.Runtime == "web":
		return "Web kiosk (surf)"
	}
	return "Not recorded yet"
}

// KioskStatusForConsole is the payload Dashboard Control reads with /api/status.
func (s *Service) KioskStatusForConsole() map[string]any {
	k := s.KioskRuntime()
	return map[string]any{
		"kioskRuntime":  k.Runtime,
		"kioskState":    k.State,
		"kioskReason":   k.Reason,
		"kioskUpdated":  k.Updated,
		"kioskFallback": k.Fallback,
		"kioskLabel":    KioskDisplayLabel(k),
	}
}
