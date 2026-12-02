use std::path::{Path, PathBuf};

use process::testing::{Shipped, files_under};
use protocol::StampedBuild;
use protocol::paths::{DaemonFiles, ENV_HOME, HOME_VAR, Paths, cli_file, resolve};

use super::placed::place_build;

fn paths_in(dir: &Path) -> Paths {
    let home = dir.join("home").display().to_string();
    let data = dir.join("data").display().to_string();
    resolve(|name| match name {
        HOME_VAR => Some(home.clone()),
        ENV_HOME => Some(data.clone()),
        _ => None,
    })
    .unwrap()
}

/// A release as its archive unpacks, in a folder `which` of `dir`, whose programs each hold `which`, to tell it by.
fn unpacked(shipped: Shipped, dir: &Path, which: &str) -> (DaemonFiles, PathBuf) {
    let from = dir.join(which);
    std::fs::create_dir_all(&from).unwrap();
    let cli = from.join(cli_file());
    std::fs::write(&cli, which).unwrap();
    (shipped.install(&cli, &from).unwrap(), cli)
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The names a build's directory has once it's placed, with nothing left of the copying.
fn placed_names(daemon: &DaemonFiles) -> Vec<String> {
    let mut names = vec![daemon.whole().file_name().unwrap().to_string_lossy().into_owned(), cli_file()];
    names.sort();
    names
}

#[test]
fn placing_a_build_points_the_service_at_it_and_leaves_the_build_before_it_as_it_was() {
    for shipped in Shipped::EACH {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());
        let first = StampedBuild::new("0.1.7", 7).unwrap();
        let second = StampedBuild::new("0.1.8", 8).unwrap();
        let (daemon, cli) = unpacked(shipped, dir.path(), "first");
        place_build(&paths, &first, &daemon, &cli).unwrap();
        let (daemon, cli) = unpacked(shipped, dir.path(), "second");

        place_build(&paths, &second, &daemon, &cli).unwrap();

        let current = paths.service_current();
        assert_eq!(std::fs::read_link(&current).unwrap(), Path::new(&second.dir_name()), "{shipped:?}");
        for (build, holds) in [(current.clone(), "second"), (paths.service_build(&first), "first")] {
            let placed = daemon.in_service_build(&build);
            assert_eq!(std::fs::read_to_string(placed.program()).unwrap(), holds, "{shipped:?}");
            assert_eq!(std::fs::read_to_string(build.join(cli_file())).unwrap(), holds, "{shipped:?}");
            assert_eq!(files_under(placed.whole()), files_under(daemon.whole()), "{shipped:?}");
            assert_eq!(names_in(&build), placed_names(&daemon), "{shipped:?}");
        }
        let mut builds = vec!["current".to_owned(), first.dir_name(), second.dir_name()];
        builds.sort();
        assert_eq!(names_in(&paths.service_builds_dir()), builds, "{shipped:?}");
        assert!(paths.log.exists(), "{shipped:?}");
    }
}

/// As installing a service again does, when its builds were kept as it was removed. A rename replaces a program, and
/// can't replace a bundle, which a hub or a worker may be running from.
#[test]
fn placing_a_build_that_is_there_already_points_the_service_back_at_it_and_leaves_its_bundle() {
    for shipped in Shipped::EACH {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());
        let first = StampedBuild::new("0.1.7", 7).unwrap();
        let second = StampedBuild::new("0.1.8", 8).unwrap();
        let (daemon, cli) = unpacked(shipped, dir.path(), "first");
        place_build(&paths, &first, &daemon, &cli).unwrap();
        place_build(&paths, &second, &daemon, &cli).unwrap();
        let (daemon, cli) = unpacked(shipped, dir.path(), "again");

        let again = place_build(&paths, &first, &daemon, &cli);

        assert!(again.is_ok(), "{shipped:?}: {again:?}");
        let current = paths.service_current();
        assert_eq!(std::fs::read_link(&current).unwrap(), Path::new(&first.dir_name()), "{shipped:?}");
        let placed = daemon.in_service_build(&current);
        let holds = match shipped {
            Shipped::Program => "again",
            Shipped::Bundle => "first",
        };
        assert_eq!(std::fs::read_to_string(placed.program()).unwrap(), holds, "{shipped:?}");
        assert_eq!(std::fs::read_to_string(current.join(cli_file())).unwrap(), "again", "{shipped:?}");
        assert_eq!(names_in(&current), placed_names(&daemon), "{shipped:?}");
    }
}

#[cfg(unix)]
#[test]
fn a_placed_build_is_only_its_user_s() {
    use std::os::unix::fs::PermissionsExt as _;
    for shipped in Shipped::EACH {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());
        let build = StampedBuild::new("0.1.7", 7).unwrap();
        let (daemon, cli) = unpacked(shipped, dir.path(), "first");

        place_build(&paths, &build, &daemon, &cli).unwrap();

        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&paths.data_dir), 0o700, "{shipped:?}");
        assert_eq!(mode(&paths.service_build(&build)), 0o700, "{shipped:?}");
        assert_eq!(mode(&paths.log), 0o600, "{shipped:?}");
    }
}
