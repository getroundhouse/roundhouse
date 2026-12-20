//! What the tests of placing a build, of copying one and of handing over to one share.

#[cfg(unix)]
pub(crate) use std::os::unix::fs::symlink as link;
#[cfg(windows)]
pub(crate) use std::os::windows::fs::symlink_dir as link;
use std::path::{Path, PathBuf};

use process::testing::Shipped;
use protocol::paths::{DaemonFiles, ENV_HOME, HOME_VAR, Paths, cli_file, resolve};

/// The paths of someone whose home is the folder `home` of `dir`, with their data in the folder `data` of it.
pub(super) fn paths_in(dir: &Path) -> Paths {
    let home = dir.join("home").display().to_string();
    let data = dir.join("data").display().to_string();
    resolve(|name| match name {
        HOME_VAR => Some(home.clone()),
        ENV_HOME => Some(data.clone()),
        _ => None,
    })
    .unwrap()
}

/// A release as its archive unpacks, in a folder `which` of `dir`, with `which` in each program.
pub(super) fn unpacked(shipped: Shipped, dir: &Path, which: &str) -> (DaemonFiles, PathBuf) {
    let from = dir.join(which);
    std::fs::create_dir_all(&from).unwrap();
    let cli = from.join(cli_file());
    std::fs::write(&cli, which).unwrap();
    let worker = dir.join(format!("{which}-worker"));
    std::fs::write(&worker, format!("{which} worker")).unwrap();
    (shipped.install_pair(&cli, &worker, &from).unwrap(), cli)
}

pub(super) fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}
