package main

import (
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
)

// The display is dual-runtime since 2.0.0. On a native device the loop in
// `kiosk.sh` runs `bin/dashgo-kiosk run --port N`, which the release ships as a
// selector that execs `bin/dashgo-kiosk-linux-<arch>`; on a web device it runs
// `surf <url>`. A recycle that only says `pkill -x surf` therefore reports
// success and changes nothing on every native device (Control's "Restart
// browser"), so the recycle has to name the runtime it found.
//
// Three identities are read from /proc, never from `comm`: the kernel truncates
// `comm` to 15 characters ("dashgo-kiosk-li") and appends " (deleted)" to
// `/proc/<pid>/exe` once an update has replaced the file under a live child.
// The launcher (`kiosk.sh`) and its hang watchdog are shell processes, so the
// executable-name match below can only ever select the presenter itself, and the
// `run` argument match skips the transient `--scene-name splash|safe-mode`
// status pages the launcher paints while the display is down. The executable
// must also live in THIS install's bin/ directory, so a second checkout on the
// same machine is never recycled.

// procRoot is the process table this server recycles from. Tests point it at a
// fixture tree; on a device it is /proc.
var procRoot = "/proc"

// stopDisplayProcess sends the one signal the launcher already treats as a clean
// restart: kiosk.sh counts 0/143 as an ordinary exit and only records a strike
// for any other code, so a SIGTERM recycles the presenter without spending one
// of the three strikes that hand the display to the web runtime.
var stopDisplayProcess = signalDisplayStop

// displayCommand runs the web-runtime recycle (`pkill -x surf`). Tests replace it
// to prove the native path never falls back to it.
var displayCommand = runCmd

// kioskExeIsNative reports whether an executable path is the native kiosk, in
// either shipped name and with the " (deleted)" suffix an update leaves behind.
func kioskExeIsNative(exe string) bool {
	base := filepath.Base(exe)
	base = strings.TrimSuffix(base, " (deleted)")
	return base == "dashgo-kiosk" || strings.HasPrefix(base, "dashgo-kiosk-linux-")
}

// kioskArgvIsPresenter reports whether a raw /proc/<pid>/cmdline is the
// long-running presenter (`dashgo-kiosk run ...`) and not a status page
// (`dashgo-kiosk --scene-name splash`, `--scene-name safe-mode`).
func kioskArgvIsPresenter(cmdline []byte) bool {
	args := strings.Split(string(cmdline), "\x00")
	if len(args) < 2 || args[1] != "run" {
		return false
	}
	for _, arg := range args {
		if arg == "--scene-name" {
			return false
		}
	}
	return true
}

// displayBinRoots is the install's own bin/ directory, plus the resolved path
// when it is reached through a symlink: /proc reports the resolved executable.
func displayBinRoots(binDir string) []string {
	if binDir == "" {
		return nil
	}
	roots := []string{filepath.Clean(binDir)}
	if resolved, err := filepath.EvalSymlinks(binDir); err == nil && resolved != roots[0] {
		roots = append(roots, resolved)
	}
	return roots
}

// exeInRoots reports whether the executable is inside one of this install's
// bin/ directories. No roots means no restriction (a caller with no install).
func exeInRoots(exe string, roots []string) bool {
	if len(roots) == 0 {
		return true
	}
	for _, root := range roots {
		if strings.HasPrefix(exe, root+string(filepath.Separator)) {
			return true
		}
	}
	return false
}

// nativeProcesses lists this install's native kiosk processes owned by uid: the
// live presenters, and the transient `--scene-name splash|safe-mode` status pages
// the launcher shows while the display is down. A process is only matched when its
// executable is the kiosk, its executable lives in this install, and it is not the
// launcher or the watchdog (both shell processes).
func nativeProcesses(root string, uid int, roots []string) (presenters, statusPages []int) {
	entries, err := os.ReadDir(root)
	if err != nil {
		return nil, nil
	}
	for _, entry := range entries {
		pid, err := strconv.Atoi(entry.Name())
		if err != nil || pid <= 0 {
			continue
		}
		dir := filepath.Join(root, entry.Name())
		if owner, ok := procOwnerUID(dir); !ok || owner != uid {
			continue
		}
		exe, err := os.Readlink(filepath.Join(dir, "exe"))
		if err != nil || !kioskExeIsNative(exe) || !exeInRoots(exe, roots) {
			continue
		}
		cmdline, err := os.ReadFile(filepath.Join(dir, "cmdline"))
		if err != nil {
			continue
		}
		if kioskArgvIsPresenter(cmdline) {
			presenters = append(presenters, pid)
		} else {
			statusPages = append(statusPages, pid)
		}
	}
	sort.Ints(presenters)
	sort.Ints(statusPages)
	return presenters, statusPages
}

// nativeDisplayPids is the presenter list alone: the processes a recycle targets.
func nativeDisplayPids(root string, uid int, roots []string) []int {
	presenters, _ := nativeProcesses(root, uid, roots)
	return presenters
}

// restartDisplay recycles whatever the display is actually running and reports
// which runtime it found. It answers before the display has exited: on a native
// device the caller IS that process, so the reply is written first and the
// launcher's loop relaunches the presenter on its own schedule.
func (a *app) restartDisplay() map[string]any {
	presenters, statusPages := nativeProcesses(procRoot, os.Getuid(), displayBinRoots(a.binDir))
	if len(presenters) > 0 {
		stopped := make([]int, 0, len(presenters))
		for _, pid := range presenters {
			if err := stopDisplayProcess(pid); err == nil {
				stopped = append(stopped, pid)
			}
		}
		if len(stopped) > 0 {
			return map[string]any{"restarted": true, "runtime": "native", "pids": stopped}
		}
	}
	if len(statusPages) > 0 {
		// The launcher is painting a splash/safe-mode page: there is no presenter to
		// recycle yet, and the launcher owns what happens next. Say so instead of
		// claiming the web runtime this device never runs.
		return map[string]any{"restarted": false, "runtime": "native", "detail": "status page"}
	}
	// Web runtime (or nothing to recycle): the 1.5.x behaviour, unchanged.
	rc := displayCommand("pkill", "-x", "surf")
	return map[string]any{"restarted": rc == 0, "runtime": "web"}
}
