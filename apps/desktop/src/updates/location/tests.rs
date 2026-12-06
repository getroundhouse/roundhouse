use std::os::unix::fs::PermissionsExt as _;

use super::*;

fn bundle_in_a_folder() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Roundhouse.app");
    std::fs::create_dir(&bundle).unwrap();
    (dir, bundle)
}

#[test]
fn an_app_it_can_replace_has_no_problem() {
    let (_dir, bundle) = bundle_in_a_folder();

    assert_eq!(cant_install(&bundle), None);
}

#[spec_link::spec("updates/build-line.md", "an-app-that-can-t-replace-itself-where-it-s-installed-says-so-as-it-opens")]
#[test]
fn an_app_macos_translocated_is_asked_to_move() {
    let bundle = PathBuf::from("/private/var/folders/xy/T/AppTranslocation/0A1B/d/Roundhouse.app");

    assert_eq!(cant_install(&bundle).map(|problem| problem.kind), Some(Kind::Translocated));
}

#[spec_link::spec("updates/build-line.md", "an-app-that-can-t-replace-itself-where-it-s-installed-says-so-as-it-opens")]
#[test]
fn an_app_in_a_folder_this_user_cant_change_says_so() {
    let (dir, bundle) = bundle_in_a_folder();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();

    let problem = cant_install(&bundle);

    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(problem.map(|problem| problem.kind), Some(Kind::ReadOnly));
}

/// Velopack replaces a Mac app's whole bundle.
#[cfg(target_os = "macos")]
#[spec_link::spec("updates/build-line.md", "an-app-that-can-t-replace-itself-where-it-s-installed-says-so-as-it-opens")]
#[test]
fn an_app_this_user_cant_change_says_so_even_in_a_folder_it_can() {
    let (_dir, bundle) = bundle_in_a_folder();
    std::fs::set_permissions(&bundle, std::fs::Permissions::from_mode(0o555)).unwrap();

    let problem = cant_install(&bundle);

    std::fs::set_permissions(&bundle, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(problem.map(|problem| problem.kind), Some(Kind::ReadOnly));
}

/// Velopack moves a new image file over the old one on Linux, which only needs the folder.
#[cfg(target_os = "linux")]
#[spec_link::spec("updates/build-line.md", "an-app-that-can-t-replace-itself-where-it-s-installed-says-so-as-it-opens")]
#[test]
fn an_image_this_user_cant_change_in_a_folder_it_can_has_no_problem() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("Roundhouse-linux-amd64.AppImage");
    std::fs::write(&image, b"").unwrap();
    std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o555)).unwrap();

    assert_eq!(cant_install(&image), None);
}
