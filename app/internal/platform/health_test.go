package platform

import "testing"

// Soak 2026-12-08 (P6 guard): "recovering" is a REAL health level — the resilience
// library writes level:"recovering" for safe-mode (dashboard-resilience-lib.sh) and
// the device/data roll-up deliberately skips it (HealthRank keeps it out of the
// ranking). Mapping it to ok in HealthFactFromState would hide safe-mode from
// /api/health. The postUpdate stale-level fix belongs in the state-keyed override
// in DeviceHealth, NOT here. This test pins that boundary.
func TestHealthFactFromStateKeepsRecovering(t *testing.T) {
	f := HealthFactFromState("safeMode", "device", map[string]any{"level": "recovering", "state": "safe-mode"})
	if f.Level != "recovering" {
		t.Fatalf("HealthFactFromState mapped recovering -> %q; safe-mode must stay visible", f.Level)
	}
	// A state-only marker with recovering must also stay recovering.
	f2 := HealthFactFromState("x", "device", map[string]any{"state": "recovering"})
	if f2.Level != "recovering" {
		t.Fatalf("state-only recovering mapped -> %q", f2.Level)
	}
	// Sanity: the mappings that SHOULD exist still work.
	if got := HealthFactFromState("y", "device", map[string]any{"state": "success"}); got.Level != "ok" {
		t.Fatalf("success mapped -> %q, want ok", got.Level)
	}
	if got := HealthFactFromState("z", "device", map[string]any{"state": "failed"}); got.Level != "failing" {
		t.Fatalf("failed mapped -> %q, want failing", got.Level)
	}
}
