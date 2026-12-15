package settings

import (
	"encoding/json"
	"os"
	"regexp"
	"strings"

	"github.com/DashDashGoApp/Dash-Go/app/internal/fileio"
)

// retiredProfileKey is the stored performance-profile name of the 1.5.26 line.
// The three profiles collapsed into one derived tier (see tier.go), so the key
// is retired from settings.json, its .last-good snapshot, and config.local.js.
// Every value the presets owned (showSeconds, weeksAbove, weeksBelow,
// rowHeight, sidebarWidth, showInteractiveMaps, weatherAlerts) is kept exactly
// as the household saved it — the migration never resets a value.
const retiredProfileKey = "profile"

// The property must sit at the start of a line or right after `{` or `,`, so a
// decoy such as `data-profile:` or `layoutProfile:` is never rewritten.
var reConfigLocalProfile = regexp.MustCompile(`(?m)(^|[\s,{])(?:"profile"|profile)(\s*:\s*)(?:"[^"]*"|'[^']*')(\s*,?)`)

// stripRetiredProfile drops the retired key from an already-decoded object and
// reports whether anything changed.
func stripRetiredProfile(values map[string]any) bool {
	if _, present := values[retiredProfileKey]; !present {
		return false
	}
	delete(values, retiredProfileKey)
	return true
}

// withoutRetiredProfile returns the same map when the retired key is absent, so
// the hot write path costs no copy for already-migrated settings.
func withoutRetiredProfile(values map[string]any) map[string]any {
	if _, present := values[retiredProfileKey]; !present {
		return values
	}
	out := CloneMap(values)
	delete(out, retiredProfileKey)
	return out
}

// migrateRetiredProfileFile rewrites one JSON settings file without the retired
// key. A missing or unreadable file is left alone: settings.json is user-owned
// state and is never created here.
func (s *Service) migrateRetiredProfileFile(path string) (bool, error) {
	body, err := os.ReadFile(path)
	if err != nil {
		return false, nil
	}
	var values map[string]any
	if err := json.Unmarshal(body, &values); err != nil {
		return false, nil
	}
	if !stripRetiredProfile(values) {
		return false, nil
	}
	return true, fileio.WriteJSON(path, values)
}

// migrateRetiredProfileFiles is the upgrade step for a 1.5.26 install: the live
// settings file and the last-good snapshot both lose the retired name while
// keeping every saved value. It runs before boot validation so an old
// hand-written value such as "custom" can no longer make a file invalid.
func (s *Service) migrateRetiredProfileFiles() {
	changed := false
	for _, path := range []string{s.settingsFile, s.lastGoodFile()} {
		if wrote, err := s.migrateRetiredProfileFile(path); err == nil && wrote {
			changed = true
		}
	}
	if changed {
		s.Invalidate()
	}
}

// syncConfigLocalTier publishes the derived tier into config.local.js, the one
// file the web fallback and the kiosk shells read themselves. The line is
// generated runtime state, not a preference: any value an older installer or a
// hand edit left behind is replaced by the derived tier.
func (s *Service) syncConfigLocalTier(tier string) {
	body, err := os.ReadFile(s.configLocal)
	if err != nil || tier == "" {
		return
	}
	text := string(body)
	jsValue := `"` + tier + `"`
	var next string
	switch {
	case reConfigLocalProfile.MatchString(text):
		next = reConfigLocalProfile.ReplaceAllString(text, "${1}profile: "+jsValue+"${3}")
	case strings.Contains(text, "{"):
		at := strings.Index(text, "{") + 1
		next = text[:at] + "\n  profile: " + jsValue + "," + text[at:]
	default:
		next = "window.DASHBOARD_LOCAL = { profile: " + jsValue + " };\n"
	}
	if next == text {
		return
	}
	_ = fileio.WriteAtomic(s.configLocal, []byte(next), 0644)
}
