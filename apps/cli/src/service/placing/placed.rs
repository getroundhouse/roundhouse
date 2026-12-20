use std::path::{Path, PathBuf};

use anyhow::Context;
use protocol::StampedBuild;
use protocol::paths::{DaemonFiles, Paths, cli_file, daemon_version_line, worker_version_line};

pub(crate) fn place(paths: &Paths) -> anyhow::Result<()> {
    let build = crate::BUILD.stamped().context("only a build stamped with its version can be installed")?;
    let this = std::env::current_exe().context("finding this program")?;
    let placed = copy_build(paths, &build, &DaemonFiles::beside(&this, Path::is_file), &this)?;
    // A bundle already in the service directory can be the one that will run.
    check_build(&placed, &build)?;
    activate(paths, &build)
}

pub(in crate::service) fn check_build(daemon: &DaemonFiles, build: &StampedBuild) -> anyhow::Result<()> {
    for (program, expected) in [
        (daemon.program(), daemon_version_line(build.version())),
        (daemon.worker(), worker_version_line(build.version())),
    ] {
        process::check_version(&program, &expected)
            .with_context(|| format!("checking {}, which the service would run", program.display()))?;
    }
    Ok(())
}

pub(super) fn copy_build(
    paths: &Paths,
    build: &StampedBuild,
    daemon: &DaemonFiles,
    cli: &Path,
) -> anyhow::Result<DaemonFiles> {
    let to = paths.service_build(build);
    private_files::create_dir_all(&to).with_context(|| format!("making {}", to.display()))?;
    let placed = daemon.in_service_build(&to);
    match daemon {
        DaemonFiles::Program(file) => {
            place_program(&daemon.worker(), &placed.worker())?;
            place_program(file, placed.whole())?;
        }
        DaemonFiles::Bundle(folder) => place_bundle(folder, &placed)?,
    }
    place_program(cli, &to.join(cli_file()))?;
    Ok(placed)
}

/// Creating the log here makes it the user's.
pub(super) fn activate(paths: &Paths, build: &StampedBuild) -> anyhow::Result<()> {
    private_files::file_options()
        .create(true)
        .append(true)
        .open(&paths.log)
        .with_context(|| format!("making {}", paths.log.display()))?;
    let current = paths.service_current();
    let linking = current.with_file_name(format!(".current.{}", std::process::id()));
    let _ = std::fs::remove_file(&linking);
    link(Path::new(&build.dir_name()), &linking).with_context(|| format!("linking {}", linking.display()))?;
    std::fs::rename(&linking, &current)
        .with_context(|| format!("pointing {} at {}", current.display(), paths.service_build(build).display()))
}

/// Renamed into place, so a hub or a worker running from one already there goes on with the file it started from.
fn place_program(from: &Path, to: &Path) -> anyhow::Result<()> {
    let partial = partial(to)?;
    process::copy_program(from, &partial).with_context(|| copying(from, &partial))?;
    std::fs::rename(&partial, to).with_context(|| moving(&partial, to))
}

/// One that's there already stays, since a rename can't replace a folder with anything in it. It's this build's
/// bundle, put there whole, and a hub or a worker may be running from it.
fn place_bundle(from: &Path, to: &DaemonFiles) -> anyhow::Result<()> {
    if to.program().exists() {
        return Ok(());
    }
    let partial = partial(to.whole())?;
    // What a process that had this one's ID left, killed while it copied.
    let _ = std::fs::remove_dir_all(&partial);
    process::copy_folder(from, &partial).with_context(|| copying(from, &partial))?;
    std::fs::rename(&partial, to.whole()).with_context(|| moving(&partial, to.whole()))
}

/// A hidden name beside where the copy goes, which the service's hub removes as it starts, once it's abandoned.
fn partial(to: &Path) -> anyhow::Result<PathBuf> {
    let name = to.file_name().context("naming the copy")?.to_string_lossy();
    Ok(to.with_file_name(format!(".{name}.{}", std::process::id())))
}

fn copying(from: &Path, to: &Path) -> String {
    format!("copying {} to {}", from.display(), to.display())
}

fn moving(from: &Path, to: &Path) -> String {
    format!("moving {} to {}", from.display(), to.display())
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

#[cfg(windows)]
fn link(target: &Path, at: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, at)
}
