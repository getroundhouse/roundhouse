use std::fs;
use std::path::Path;

use super::*;
use crate::testing::Archive;

/// Unpacks into `into` under `dir`, beside where an escape would land.
fn unpacked(dir: &Path, archive: Archive) -> Result<(), UnpackError> {
    let path = dir.join("chrome.zip");
    fs::write(&path, archive.bytes().unwrap()).unwrap();
    unpack(&path, &dir.join("into"))
}

#[test]
fn files_and_folders_are_unpacked_as_the_archive_names_them() {
    let dir = tempfile::tempdir().unwrap();
    let archive = Archive::default().dir("chrome/").dir("chrome/empty/").file("chrome/nested/strings.pak", 0o644, b"x");

    unpacked(dir.path(), archive).unwrap();

    assert_eq!(fs::read(dir.path().join("into/chrome/nested/strings.pak")).unwrap(), b"x");
    assert!(dir.path().join("into/chrome/empty").is_dir());
}

#[cfg(unix)]
#[test]
fn a_program_stays_executable_and_a_link_inside_stays_a_link() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let archive = Archive::default()
        .file("app/Versions/158/Framework", 0o755, b"framework")
        .file("app/Versions/158/notes", 0o644, b"notes")
        .link("app/Versions/Current", "158")
        .link("app/Framework", "Versions/Current/Framework")
        .link("app/Versions/158/Up", "../../Versions/158/notes");

    unpacked(dir.path(), archive).unwrap();

    let into = dir.path().join("into/app");
    let mode = |name: &str| fs::metadata(into.join(name)).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode("Versions/158/Framework"), mode("Versions/158/notes")), (0o755, 0o644));
    assert_eq!(fs::read_link(into.join("Framework")).unwrap(), Path::new("Versions/Current/Framework"));
    assert_eq!(fs::read(into.join("Framework")).unwrap(), b"framework");
    assert_eq!(fs::read(into.join("Versions/158/Up")).unwrap(), b"notes");
}

#[cfg(unix)]
#[test]
fn a_setuid_bit_isnt_kept() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();

    unpacked(dir.path(), Archive::default().file("chrome_sandbox", 0o4755, b"helper")).unwrap();

    let mode = fs::metadata(dir.path().join("into/chrome_sandbox")).unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o755);
}

#[test]
fn an_entry_that_would_land_outside_the_folder_is_refused_and_nothing_is_written_there() {
    let names = ["../escaped", "chrome/../../escaped", "/escaped", "chrome/./escaped", "chrome//escaped"];
    for name in names {
        let dir = tempfile::tempdir().unwrap();

        let unpacked = unpacked(dir.path(), Archive::default().file(name, 0o644, b"x"));

        assert!(matches!(&unpacked, Err(UnpackError::Outside(refused)) if refused == name), "{name}: {unpacked:?}");
        assert!(!dir.path().join("escaped").exists(), "{name}");
    }
}

#[test]
fn a_link_that_points_outside_the_folder_is_refused() {
    for target in ["../..", "/etc", "../../outside", "chrome/../../outside", "lib/../../.."] {
        let dir = tempfile::tempdir().unwrap();

        let unpacked = unpacked(dir.path(), Archive::default().link("chrome/link", target));

        assert!(
            matches!(&unpacked, Err(UnpackError::LinkOutside { target: refused, .. }) if refused == target),
            "{target}: {unpacked:?}"
        );
        assert!(!dir.path().join("into/chrome/link").exists(), "{target}");
    }
}

/// Were the second entry written, it would follow the link out of the folder, had the link been allowed somewhere
/// that let it point out, or a later link changed where it points.
#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let archive = Archive::default().dir("chrome/real/").link("chrome/link", "real").file("chrome/link/x", 0o644, b"x");

    let unpacked = unpacked(dir.path(), archive);

    assert!(matches!(&unpacked, Err(UnpackError::Outside(name)) if name == "chrome/link/x"), "{unpacked:?}");
    assert!(!dir.path().join("into/chrome/real/x").exists());
}

#[test]
fn an_archive_is_unpacked_only_into_a_new_folder() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("into")).unwrap();

    let unpacked = unpacked(dir.path(), Archive::default().file("chrome", 0o644, b"x"));

    assert!(matches!(unpacked, Err(UnpackError::Write { .. })), "{unpacked:?}");
}
