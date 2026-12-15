// Font faces: the installer downloads DM Mono / Libre Franklin (OFL) into ui/fonts; DejaVu comes from the OS.
// T2b: the face list is built by `fontreg` — served dir + allowlisted system dirs, family/weight read from
// each font's name/OS-2 tables instead of this file's old hardcoded (name, weight, file) list.
use super::Face;

pub fn load_faces(dir: &str) -> Vec<Face> { super::fontreg::load_faces(dir) }
