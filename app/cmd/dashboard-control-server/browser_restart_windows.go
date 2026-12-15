//go:build windows

package main

import "errors"

// The Showcase runtime this package also builds for has no /proc table and no
// kiosk launcher, so the native scan finds nothing and the web recycle is the
// only path (exactly as before 2.0.0).
func procOwnerUID(string) (int, bool) { return 0, false }

func signalDisplayStop(int) error {
	return errors.New("display recycle is not supported on this platform")
}
