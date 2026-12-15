package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// nativeKioskManifest is the 2.0.0 release-manifest shape the staged Builder
// writes: the historical `runtime` field stays "go" for the Go server, and the
// explicit `kioskRuntime` declaration plus the kiosk payload files say the
// display runtime is the native kiosk.
const nativeKioskManifest = `{
  "app": "dash-go",
  "displayName": "Dash-Go",
  "runtime": "go",
  "kioskRuntime": "native",
  "schema": 1,
  "version": "2.0.0",
  "files": [
    {"path": "index.html", "sha256": "aa", "size": 1},
    {"path": "bin/dashgo-kiosk", "sha256": "bb", "size": 1},
    {"path": "bin/dashgo-kiosk-linux-amd64", "sha256": "cc", "size": 1},
    {"path": "kiosk-data/themes/basic_palette.json", "sha256": "dd", "size": 1},
    {"path": "kiosk-data/visual/styles_1920x1080.json", "sha256": "ee", "size": 1}
  ]
}`

func writeManifestFixture(t *testing.T, body string) string {
	t.Helper()
	path := filepath.Join(t.TempDir(), "manifest.json")
	if err := os.WriteFile(path, []byte(body), 0600); err != nil {
		t.Fatal(err)
	}
	return path
}

func TestReadReleaseManifestAcceptsNativeKioskDeclaration(t *testing.T) {
	manifest, err := readReleaseManifest(writeManifestFixture(t, nativeKioskManifest))
	if err != nil {
		t.Fatalf("native kiosk manifest rejected: %v", err)
	}
	if manifest.Version != "2.0.0" || manifest.Runtime != "go" || manifest.KioskRuntime != "native" {
		t.Fatalf("declaration not read back: %#v", manifest)
	}
}

func TestReadReleaseManifestFailsClosedWithoutNativeKioskDeclaration(t *testing.T) {
	cases := []struct {
		name string
		body string
		want string
	}{
		{"missing kioskRuntime", strings.Replace(nativeKioskManifest, `  "kioskRuntime": "native",`+"\n", "", 1), "kioskRuntime"},
		{"web kioskRuntime", strings.Replace(nativeKioskManifest, `"kioskRuntime": "native"`, `"kioskRuntime": "web"`, 1), "kioskRuntime"},
		{"runtime changed", strings.Replace(nativeKioskManifest, `"runtime": "go"`, `"runtime": "native-kiosk"`, 1), "runtime"},
		{"no selector", strings.Replace(nativeKioskManifest, `    {"path": "bin/dashgo-kiosk", "sha256": "bb", "size": 1},`+"\n", "", 1), "selector"},
		{"no arch binary", strings.Replace(nativeKioskManifest, `    {"path": "bin/dashgo-kiosk-linux-amd64", "sha256": "cc", "size": 1},`+"\n", "", 1), "per-architecture"},
		{"no palette", strings.Replace(nativeKioskManifest, `    {"path": "kiosk-data/themes/basic_palette.json", "sha256": "dd", "size": 1},`+"\n", "", 1), "palette"},
		{"no style table", strings.Replace(nativeKioskManifest, `    {"path": "kiosk-data/visual/styles_1920x1080.json", "sha256": "ee", "size": 1}`+"\n", "    {\"path\": \"kiosk-data/visual/README.txt\", \"sha256\": \"ee\", \"size\": 1}"+"\n", 1), "style table"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if tc.body == nativeKioskManifest {
				t.Fatal("fixture was not modified")
			}
			_, err := readReleaseManifest(writeManifestFixture(t, tc.body))
			if err == nil {
				t.Fatal("manifest without a complete native kiosk declaration was accepted")
			}
			if !strings.Contains(err.Error(), tc.want) {
				t.Fatalf("error %q does not explain the missing %s", err, tc.want)
			}
		})
	}
}

func TestReadReleaseManifestKeepsFifteenXManifestsUnchanged(t *testing.T) {
	body := `{"runtime":"go","version":"1.5.26","files":[{"path":"index.html","sha256":"aa"}]}`
	manifest, err := readReleaseManifest(writeManifestFixture(t, body))
	if err != nil {
		t.Fatalf("1.5.x manifest rejected: %v", err)
	}
	if manifest.KioskRuntime != "" {
		t.Fatalf("1.5.x manifest unexpectedly declares kioskRuntime=%q", manifest.KioskRuntime)
	}
}

// The device that upgrades 1.5.26 -> 2.0.0 verifies the downloaded 2.0.0
// manifest with the code already installed: the v1.5.26 reader, which knows
// only `version` and `files`. These two types and readReleaseManifestV1526 are
// a verbatim replay of that reader (git show v1.5.26:app/cmd/.../release_manifest_cli.go)
// so the compatibility claim is exercised, not assumed.
type releaseManifestFileV1526 struct {
	Path   string `json:"path"`
	SHA256 string `json:"sha256"`
}

type releaseManifestV1526 struct {
	Version string                     `json:"version"`
	Files   []releaseManifestFileV1526 `json:"files"`
}

func readReleaseManifestV1526(data []byte) (releaseManifestV1526, error) {
	var manifest releaseManifestV1526
	if err := json.Unmarshal(data, &manifest); err != nil {
		return releaseManifestV1526{}, err
	}
	if strings.TrimSpace(manifest.Version) == "" || len(manifest.Files) == 0 {
		return releaseManifestV1526{}, os.ErrInvalid
	}
	for _, item := range manifest.Files {
		if !safeReleasePath(item.Path) {
			return releaseManifestV1526{}, os.ErrInvalid
		}
	}
	return manifest, nil
}

func TestV1526ReaderAcceptsTheNewManifest(t *testing.T) {
	data, err := os.ReadFile(writeManifestFixture(t, nativeKioskManifest))
	if err != nil {
		t.Fatal(err)
	}
	old, err := readReleaseManifestV1526(data)
	if err != nil {
		t.Fatalf("the v1.5.26 reader rejects the 2.0.0 manifest: %v", err)
	}
	if old.Version != "2.0.0" {
		t.Fatalf("v1.5.26 reader read version %q", old.Version)
	}
	if len(old.Files) != 5 {
		t.Fatalf("v1.5.26 reader read %d files, want 5", len(old.Files))
	}
}
