package settings

import (
	"os"
	"strings"
)

// Dash-Go runs ONE performance tier. The old Lite/Balanced/Enhanced picker is
// gone: the balanced look and behaviour is the base everywhere, and a Pi
// Zero-class board is the only device that still needs the low-memory runtime.
// The tier is therefore DERIVED from the board, never stored as a preference.
const (
	TierLite     = "lite"
	TierBalanced = "balanced"
)

// deviceModelFile is the kernel's device-tree model node. Hosts without a
// device tree (x86 build machines, VMs) read as the balanced tier.
var deviceModelFile = "/proc/device-tree/model"

// RuntimeTierForModel maps a device-tree model string to the one runtime tier.
// "Zero" covers Raspberry Pi Zero, Zero W and Zero 2 W.
func RuntimeTierForModel(model string) string {
	if strings.Contains(model, "Zero") {
		return TierLite
	}
	return TierBalanced
}

// RuntimeTier reports the tier this device runs. DASHGO_DEVICE_MODEL overrides
// the device tree so tests and emulation can exercise either tier; the shell
// helpers derive the same answer from the same node.
func RuntimeTier() string {
	if model, ok := os.LookupEnv("DASHGO_DEVICE_MODEL"); ok {
		return RuntimeTierForModel(model)
	}
	body, err := os.ReadFile(deviceModelFile)
	if err != nil {
		return TierBalanced
	}
	return RuntimeTierForModel(string(body))
}
