//go:build !windows

package main

import (
	"os"
	"syscall"
)

// procOwnerUID reads the owner of a /proc/<pid> directory, so a second user's
// kiosk on a shared machine is never a recycle candidate.
func procOwnerUID(dir string) (int, bool) {
	info, err := os.Lstat(dir)
	if err != nil {
		return 0, false
	}
	stat, ok := info.Sys().(*syscall.Stat_t)
	if !ok {
		return 0, false
	}
	return int(stat.Uid), true
}

// signalDisplayStop asks one presenter to exit. SIGTERM is what the launcher's
// own recycle sends: kiosk.sh treats rc 0 and 143 as an ordinary exit, so the
// restart spends no strike and the loop relaunches the native kiosk itself.
func signalDisplayStop(pid int) error {
	return syscall.Kill(pid, syscall.SIGTERM)
}
