package main

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"reflect"
	"testing"
)

// fakeProcPID writes one /proc/<pid> directory: an `exe` symlink and a NUL-
// separated `cmdline`, exactly what the kernel exposes for a live presenter.
func fakeProcPID(t *testing.T, root, pid, exe string, argv ...string) {
	t.Helper()
	dir := filepath.Join(root, pid)
	if err := os.MkdirAll(dir, 0755); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(exe, filepath.Join(dir, "exe")); err != nil {
		t.Fatal(err)
	}
	cmdline := ""
	for _, arg := range argv {
		cmdline += arg + "\x00"
	}
	if err := os.WriteFile(filepath.Join(dir, "cmdline"), []byte(cmdline), 0644); err != nil {
		t.Fatal(err)
	}
}

// recycleProbe swaps the process table, the signalling, and the surf command for
// a test's own, and restores them when the test ends.
type recycleProbe struct {
	root  string
	kills []int
	cmds  [][]string
}

func probeRecycle(t *testing.T) *recycleProbe {
	t.Helper()
	probe := &recycleProbe{root: t.TempDir()}
	oldRoot, oldStop, oldCmd := procRoot, stopDisplayProcess, displayCommand
	t.Cleanup(func() { procRoot, stopDisplayProcess, displayCommand = oldRoot, oldStop, oldCmd })
	procRoot = probe.root
	stopDisplayProcess = func(pid int) error {
		probe.kills = append(probe.kills, pid)
		return nil
	}
	displayCommand = func(name string, args ...string) int {
		probe.cmds = append(probe.cmds, append([]string{name}, args...))
		return 0
	}
	return probe
}

func TestNativeDisplayPidsFindsOnlyThePresenter(t *testing.T) {
	a := testProfileApp(t)
	probe := probeRecycle(t)
	kiosk := filepath.Join(a.binDir, "dashgo-kiosk-linux-amd64")
	// The shipped shape: the selector exec'd the per-arch binary and an update
	// has already replaced the file under the live child (" (deleted)").
	fakeProcPID(t, probe.root, "4100", kiosk+" (deleted)", "dashgo-kiosk-linux-amd64", "run", "--port", "8090")
	// The launcher (kiosk.sh) and its hang watchdog: shell processes, never candidates.
	fakeProcPID(t, probe.root, "4099", "/usr/bin/bash", filepath.Join(a.dash, "kiosk.sh"))
	fakeProcPID(t, probe.root, "4098", "/usr/bin/bash", "bash", "-c", "kiosk_native_hang_watch 4100")
	// The transient native status page the launcher paints while the display is down.
	fakeProcPID(t, probe.root, "4101", kiosk, "dashgo-kiosk-linux-amd64", "--scene-name", "safe-mode")
	// A web-runtime child: surf is not the native kiosk.
	fakeProcPID(t, probe.root, "4102", "/usr/bin/surf", "surf", "http://127.0.0.1:8090/")
	// Another checkout's kiosk on the same machine belongs to that install.
	fakeProcPID(t, probe.root, "4103", "/opt/other/bin/dashgo-kiosk-linux-amd64", "dashgo-kiosk-linux-amd64", "run", "--port", "8091")

	got := nativeDisplayPids(probe.root, os.Getuid(), displayBinRoots(a.binDir))
	if !reflect.DeepEqual(got, []int{4100}) {
		t.Fatalf("native display pids = %v, want [4100]", got)
	}
	_, pages := nativeProcesses(probe.root, os.Getuid(), displayBinRoots(a.binDir))
	if !reflect.DeepEqual(pages, []int{4101}) {
		t.Fatalf("native status pages = %v, want [4101]", pages)
	}
}

// A device sitting on the launcher's splash/safe-mode page has no presenter to
// recycle: the answer must still name the native runtime, not claim Surf.
func TestRestartDisplayNamesTheNativeRuntimeOnAStatusPage(t *testing.T) {
	a := testProfileApp(t)
	probe := probeRecycle(t)
	fakeProcPID(t, probe.root, "4101", filepath.Join(a.binDir, "dashgo-kiosk-linux-amd64"), "dashgo-kiosk-linux-amd64", "--scene-name", "safe-mode")

	payload := a.restartDisplay()
	if payload["runtime"] != "native" || payload["restarted"] != false {
		t.Fatalf("status-page recycle payload = %#v, want runtime=native restarted=false", payload)
	}
	if len(probe.kills) != 0 || len(probe.cmds) != 0 {
		t.Fatalf("status page must not be signalled or treated as Surf: kills=%v cmds=%v", probe.kills, probe.cmds)
	}
}

func TestRestartDisplayRecyclesTheNativeKiosk(t *testing.T) {
	a := testProfileApp(t)
	probe := probeRecycle(t)
	fakeProcPID(t, probe.root, "4100", filepath.Join(a.binDir, "dashgo-kiosk-linux-amd64"), "dashgo-kiosk-linux-amd64", "run", "--port", "8090")

	payload := a.restartDisplay()
	if payload["restarted"] != true || payload["runtime"] != "native" {
		t.Fatalf("native recycle payload = %#v, want restarted=true runtime=native", payload)
	}
	if !reflect.DeepEqual(probe.kills, []int{4100}) {
		t.Fatalf("signalled pids = %v, want [4100]", probe.kills)
	}
	if len(probe.cmds) != 0 {
		t.Fatalf("native recycle must not run the web command, ran %v", probe.cmds)
	}
}

func TestRestartDisplayKeepsSurfOnTheWebRuntime(t *testing.T) {
	a := testProfileApp(t)
	probe := probeRecycle(t)
	fakeProcPID(t, probe.root, "4102", "/usr/bin/surf", "surf", "http://127.0.0.1:8090/")

	payload := a.restartDisplay()
	if payload["restarted"] != true || payload["runtime"] != "web" {
		t.Fatalf("web recycle payload = %#v, want restarted=true runtime=web", payload)
	}
	if len(probe.kills) != 0 {
		t.Fatalf("web recycle signalled %v, want no native kill", probe.kills)
	}
	if !reflect.DeepEqual(probe.cmds, [][]string{{"pkill", "-x", "surf"}}) {
		t.Fatalf("web recycle commands = %v, want the surf recycle", probe.cmds)
	}
}

// The 1.5.26 label ("Restart browser") has to keep working on the glass: the
// endpoint the Control console posts to must answer with the runtime it recycled.
func TestBrowserRestartEndpointRecyclesTheNativeKiosk(t *testing.T) {
	a := testProfileApp(t)
	probe := probeRecycle(t)
	fakeProcPID(t, probe.root, "4100", filepath.Join(a.binDir, "dashgo-kiosk-linux-amd64"), "dashgo-kiosk-linux-amd64", "run", "--port", "8090")

	if _, err := a.setPin("2468", "60"); err != nil {
		t.Fatal(err)
	}
	request := postJSONRequest("/api/browser/restart", []byte(`{}`))
	request.Header.Set("X-Dashboard-Token", a.issueToken())
	response := httptest.NewRecorder()
	a.handle(response, request)
	if response.Code != http.StatusOK {
		t.Fatalf("restart status=%d body=%s", response.Code, response.Body.String())
	}
	var payload map[string]any
	if err := json.Unmarshal(response.Body.Bytes(), &payload); err != nil {
		t.Fatalf("restart body is not JSON: %v (%s)", err, response.Body.String())
	}
	if payload["runtime"] != "native" || payload["restarted"] != true {
		t.Fatalf("restart payload = %#v, want the native runtime recycled", payload)
	}
	if !reflect.DeepEqual(probe.kills, []int{4100}) {
		t.Fatalf("signalled pids = %v, want [4100]", probe.kills)
	}
}
