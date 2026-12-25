//! Paths, compared the way Windows compares the names on its disks: the case of the letters does not matter, in any
//! language and by Windows' own table, and neither does the kind of slash or one at the end.
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};

const SLASH: u16 = b'\\' as u16;

fn text(path: &Path) -> Vec<u16> {
    let mut text: Vec<u16> =
        path.as_os_str().encode_wide().map(|unit| if unit == u16::from(b'/') { SLASH } else { unit }).collect();
    while text.last() == Some(&SLASH) {
        text.pop();
    }
    text
}
fn equal(a: &[u16], b: &[u16]) -> bool {
    // SAFETY: both texts outlive the call, and each goes with its own length.
    a.len() == b.len()
        && unsafe { CompareStringOrdinal(a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32, 1) } == CSTR_EQUAL
}

/// The same place, as it is written. The disk is not asked, so it can be one that is not there.
pub fn same(a: &Path, b: &Path) -> bool {
    equal(&text(a), &text(b))
}
/// `path` is `folder` or something in it.
pub fn within(path: &Path, folder: &Path) -> bool {
    let (path, folder) = (text(path), text(folder));
    path.len() >= folder.len()
        && equal(&path[..folder.len()], &folder)
        && path.get(folder.len()).is_none_or(|&next| next == SLASH)
}
/// `path` is something in `folder`, not the folder itself.
pub fn inside(path: &Path, folder: &Path) -> bool {
    within(path, folder) && !same(path, folder)
}
/// One of the two holds the other, or they are the same.
pub fn overlap(a: &Path, b: &Path) -> bool {
    within(a, b) || within(b, a)
}
/// The same file on the disk, however each path gets there (a short name, a link). Paths that cannot be followed are
/// compared as they are written.
pub fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => same(a, b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(path: &str) -> &Path {
        Path::new(path)
    }
    #[test]
    fn the_case_of_a_letter_does_not_matter_in_any_language() {
        assert!(same(at(r"C:\Users\Me\Spotify"), at("c:/users/me/spotify/")));
        assert!(same(at(r"D:\Αρχεία\Παιχνίδια"), at(r"d:\ΑΡΧΕΊΑ\παιχνίδια")));
        assert!(same(at(r"C:\Users\Jürgen"), at(r"c:\users\JÜRGEN")));
        assert!(!same(at(r"D:\Αρχεία"), at(r"D:\Αρχείο")));
    }
    #[test]
    fn a_folder_holds_what_is_under_it_and_not_its_neighbour() {
        assert!(within(at(r"C:\Games\Steam"), at(r"c:\games")));
        assert!(within(at(r"C:\Games\"), at("c:/games")));
        assert!(!within(at(r"C:\Games-old"), at(r"C:\Games")));
        assert!(!within(at(r"C:\Games"), at(r"C:\Games\Steam")));
        assert!(within(at(r"D:\Παιχνίδια\A"), at(r"d:\ΠΑΙΧΝΊΔΙΑ")));
        assert!(within(at(r"C:\Games"), at(r"C:\")), "a whole drive");
        assert!(inside(at(r"C:\Games\Steam"), at(r"c:\games\")));
        assert!(!inside(at(r"C:\Games\"), at(r"c:\games")));
    }
    #[test]
    fn two_folders_overlap_either_way_round() {
        assert!(overlap(at(r"C:\Games"), at(r"c:\games\Steam")));
        assert!(overlap(at(r"C:\Games\Steam"), at(r"C:\Games")));
        assert!(!overlap(at(r"C:\Games"), at(r"C:\Games-old")));
    }
    #[test]
    fn one_file_reached_two_ways_is_the_same_file() {
        let me = std::env::current_exe().unwrap();
        let (folder, name) = (me.parent().unwrap(), me.file_name().unwrap());
        assert!(same_file(&me, &folder.join("..").join(folder.file_name().unwrap()).join(name)));
        assert!(same_file(at(r"Q:\no\such\File.exe"), at(r"q:\NO\such\file.exe")));
        assert!(!same_file(&me, folder));
    }
}
