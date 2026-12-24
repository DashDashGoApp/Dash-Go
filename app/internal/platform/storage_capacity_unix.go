//go:build !windows

package platform

import "syscall"

func platformDiskFreeMB(path string) int {
	var st syscall.Statfs_t
	if syscall.Statfs(path, &st) != nil || st.Bsize <= 0 {
		return 0
	}
	return int((st.Bavail * uint64(st.Bsize)) / (1024 * 1024))
}

// platformDiskTotalMB counts the space this user could ever fill: what is used plus what is free,
// without the blocks reserved for root, so free against total never reads fuller than df does.
func platformDiskTotalMB(path string) int {
	var st syscall.Statfs_t
	if syscall.Statfs(path, &st) != nil || st.Bsize <= 0 {
		return 0
	}
	return int(((st.Blocks - st.Bfree + st.Bavail) * uint64(st.Bsize)) / (1024 * 1024))
}
