package weather

import "testing"

// rainViewerHostAllowed is the guard that keeps a poisoned or compromised frame
// index from turning /api/radar/tile into a fetcher for any https host. The
// proxy test replaces it, so the production predicate needs its own pin: a
// bare suffix match let look-alike registrable domains through.
func TestRainViewerHostAllowedRejectsLookalikes(t *testing.T) {
	for _, host := range []string{
		"https://tilecache.rainviewer.com",
		"https://rainviewer.com",
		"https://TILECACHE.RainViewer.com",
	} {
		if !rainViewerHostAllowed(host) {
			t.Errorf("rainViewerHostAllowed(%q) = false, want true", host)
		}
	}
	for _, host := range []string{
		"https://evilrainviewer.com",
		"https://tilecache.notrainviewer.com",
		"https://tilecache.rainviewer.com.evil.example",
		"http://tilecache.rainviewer.com",
		"tilecache.rainviewer.com",
		"",
	} {
		if rainViewerHostAllowed(host) {
			t.Errorf("rainViewerHostAllowed(%q) = true, want false", host)
		}
	}
}
