use std::path::Path;
use std::{fs, io};

use fetching::FolderLock;
use fetching::serving::{NOWHERE, Reply, Server, serve};

use super::*;
use crate::listing::ListingError;
use crate::testing::{Archive, listing};
use crate::{Platform, Version};

const STABLE: &str = "158.0.8127.107";
const NEXT: &str = "159.0.8200.12";

fn version(text: &str) -> Version {
    text.parse().unwrap()
}

fn platform() -> Platform {
    Platform::of_this_machine().unwrap()
}

/// Google's listing, which names each of `versions` in turn as Stable, then the last from then on, and the archive,
/// served by a second server, since the listing names its address.
struct Google {
    listing: Server,
    archives: Server,
}

fn google(versions: &[&str], archive: Vec<u8>) -> Google {
    let archives = serve(vec![("chrome.zip".to_string(), vec![Reply::file(archive)])]).unwrap();
    let url = format!("{}/chrome.zip", archives.base);
    let listings = versions.iter().map(|named| Reply::file(listing(version(named), platform(), &url))).collect();
    Google { listing: serve(vec![("listing.json".to_string(), listings)]).unwrap(), archives }
}

fn build() -> Vec<u8> {
    Archive::build(platform(), b"the program").unwrap()
}

fn builds(dir: &Path, listing: &str) -> Builds {
    Builds::new(dir.to_path_buf(), Source { listing: format!("{listing}/listing.json"), platform: platform() })
}

fn installed(builds: &Builds) -> Vec<String> {
    builds.installed().unwrap().iter().map(|build| build.version().to_string()).collect()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    names.sort();
    names.into_iter().map(|name| name.into_string().unwrap()).collect()
}

#[test]
fn stables_build_is_downloaded_and_unpacked_whole_into_a_folder_named_for_its_version() {
    let google = google(&[STABLE], build());
    let dir = tempfile::tempdir().unwrap();
    let builds = builds(dir.path(), &google.listing.base);

    let updated = builds.update().unwrap();

    assert_eq!(updated, Updated::Downloaded(version(STABLE)));
    assert_eq!(installed(&builds), [STABLE]);
    assert_eq!(fs::read(builds.installed().unwrap()[0].program()).unwrap(), b"the program");
    assert_eq!(names(dir.path()), [".lock", STABLE], "nothing of the download is left");
}

#[test]
fn nothing_is_downloaded_while_the_newest_build_here_is_stables_or_newer() {
    let google = google(&[STABLE, STABLE, "157.0.8000.1"], build());
    let dir = tempfile::tempdir().unwrap();
    let builds = builds(dir.path(), &google.listing.base);
    builds.update().unwrap();

    let again = builds.update().unwrap();
    let older = builds.update().unwrap();

    assert_eq!([again, older], [Updated::AlreadyHere(version(STABLE)); 2]);
    assert_eq!(google.archives.asked(), ["chrome.zip"]);
}

#[test]
fn a_newer_stable_build_is_downloaded_beside_the_one_before() {
    let google = google(&[STABLE, NEXT], build());
    let dir = tempfile::tempdir().unwrap();
    let builds = builds(dir.path(), &google.listing.base);
    builds.update().unwrap();

    let updated = builds.update().unwrap();

    assert_eq!(updated, Updated::Downloaded(version(NEXT)));
    assert_eq!(installed(&builds), [NEXT, STABLE]);
}

#[test]
fn a_build_that_wont_start_is_passed_over_and_not_downloaded_again() {
    let google = google(&[STABLE], build());
    let dir = tempfile::tempdir().unwrap();
    let builds = builds(dir.path(), &google.listing.base);
    builds.update().unwrap();

    builds.mark_wont_start(&builds.installed().unwrap()[0]).unwrap();
    let updated = builds.update().unwrap();

    assert_eq!(updated, Updated::PassedOver(version(STABLE)));
    assert_eq!(installed(&builds), [] as [String; 0]);
    assert_eq!(google.archives.asked(), ["chrome.zip"]);
}

#[test]
fn making_sure_of_a_build_asks_nothing_once_there_is_one() {
    let google = google(&[STABLE], build());
    let dir = tempfile::tempdir().unwrap();
    builds(dir.path(), &google.listing.base).ensure().unwrap();

    let without_google = builds(dir.path(), NOWHERE).ensure();
    let nothing_here = builds(tempfile::tempdir().unwrap().path(), NOWHERE).ensure();

    without_google.unwrap();
    assert!(matches!(nothing_here, Err(UpdateError::Listing(ListingError::Fetch(_)))), "{nothing_here:?}");
}

#[test]
fn an_archive_that_wont_unpack_leaves_nothing_behind() {
    let escaping = Archive::default().file("../escaped", 0o644, b"x").bytes().unwrap();
    let google = google(&[STABLE], escaping);
    let dir = tempfile::tempdir().unwrap();
    let builds = builds(&dir.path().join("builds"), &google.listing.base);

    let updated = builds.update();

    assert!(matches!(updated, Err(UpdateError::Unpack(_))), "{updated:?}");
    assert_eq!(names(&dir.path().join("builds")), [".lock"]);
    assert_eq!(names(dir.path()), ["builds"]);
}

#[test]
fn tidying_keeps_the_two_newest_builds_and_marks_newer_than_them_and_nothing_left_partway() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["156.0.0.1", "157.0.0.1", "158.0.0.1", "160.0.0.1.unpacking"] {
        fs::create_dir_all(dir.path().join(name).join("chrome")).unwrap();
    }
    for name in ["155.0.0.1.wont-start", "159.0.0.1.wont-start", "160.0.0.1.zip", "161.0.0.1.zip.part", "notes"] {
        fs::write(dir.path().join(name), "").unwrap();
    }
    let builds = builds(dir.path(), NOWHERE);

    let held = FolderLock::take(dir.path()).unwrap();
    builds.tidy().unwrap();
    let while_held = names(dir.path()).len();
    drop(held);
    builds.tidy().unwrap();

    assert_eq!(while_held, 10, "nothing goes while a download may be under way");
    assert_eq!(names(dir.path()), [".lock", "157.0.0.1", "158.0.0.1", "159.0.0.1.wont-start", "notes"]);
}

/// A folder whose entries can't be removed stops removing the build it's in partway, as the hub's ending would.
#[cfg(unix)]
#[test]
fn a_build_removed_partway_isnt_taken_for_one() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    for name in ["156.0.0.1", "157.0.0.1", "158.0.0.1"] {
        fs::create_dir_all(dir.path().join(name).join("chrome")).unwrap();
    }
    fs::write(dir.path().join("156.0.0.1/chrome/program"), "").unwrap();
    let holding = |name: &str, mode| {
        let _ = fs::set_permissions(dir.path().join(name).join("chrome"), fs::Permissions::from_mode(mode));
    };
    holding("156.0.0.1", 0o555);
    let builds = builds(dir.path(), NOWHERE);

    let tidied = builds.tidy();
    let left = installed(&builds);
    holding("156.0.0.1.unpacking", 0o755);
    holding("156.0.0.1", 0o755);

    assert_eq!(left, ["158.0.0.1", "157.0.0.1"], "{tidied:?}");
}

#[test]
fn concurrent_saves_only_publish_whole_user_agents() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join(STABLE)).unwrap();
    let build = builds(dir.path(), NOWHERE).installed().unwrap().remove(0);
    let agents = ["a", "bc", "def", "ghij"].map(|s| s.repeat(4096));

    std::thread::scope(|scope| {
        for agent in &agents {
            scope.spawn(|| {
                for _ in 0..50 {
                    // Concurrent replacements can fail on macOS tmpfs. A reader must still get a whole value or a miss.
                    if let Err(error) = build.keep_user_agent(agent) {
                        eprintln!("Couldn't save a user agent: {error}");
                    }
                    if let Some(read) = build.user_agent() {
                        assert!(agents.contains(&read), "read an incomplete user agent of {} bytes", read.len());
                    }
                }
            });
        }
    });

    let saved = build.user_agent().expect("a complete user agent after the concurrent saves");
    assert!(agents.contains(&saved));
    assert_eq!(names(build.dir()), ["user-agent"]);
}

#[test]
fn a_late_user_agent_save_cant_recreate_a_removed_build() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join(STABLE)).unwrap();
    let builds = builds(dir.path(), NOWHERE);
    let build = builds.installed().unwrap().remove(0);
    fs::remove_dir(build.dir()).unwrap();

    let saved = build.keep_user_agent("Mozilla/5.0 Chrome/158.0.0.0");

    assert_eq!(saved.unwrap_err().kind(), io::ErrorKind::NotFound);
    assert!(builds.installed().unwrap().is_empty());
}
