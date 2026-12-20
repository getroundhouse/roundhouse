use std::collections::BTreeSet;
#[cfg(unix)]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(unix)]
use anyhow::Context as _;
use anyhow::ensure;
use distributions::Archive;

use crate::program::{copy, run, text};

/// The worker is built as roundhouse-worker but installed as roundhoused. Stage it under the name that
/// providers have always looked for. A provider retains its build name.
pub(crate) fn single(archive: &Archive, binary: &Path, releases: &Path) -> anyhow::Result<PathBuf> {
    let program = archive.contents.single_program()?;
    let folder = tempfile::tempdir()?;
    let staged = folder.path().join(&program.path);
    copy(binary, &staged)?;
    executable(&staged)?;
    pack(archive, folder.path(), releases)
}

/// A Mac hub travels as a sealed bundle. Include the entire directory, including the signature.
pub(super) fn pack(archive: &Archive, bins: &Path, releases: &Path) -> anyhow::Result<PathBuf> {
    let path = releases.join(&archive.file);
    let roots: BTreeSet<_> = archive
        .contents
        .programs
        .iter()
        .map(|p| p.path.split_once('/').map_or(p.path.as_str(), |(root, _)| root))
        .collect();
    run(Command::new("tar").env("COPYFILE_DISABLE", "1").arg("-czf").arg(&path).arg("-C").arg(bins).args(&roots))?;
    let mut list = Command::new("tar");
    if cfg!(target_os = "macos") {
        // macOS tar normally hides ._ files, which can invalidate the bundle on extraction.
        list.args(["--options", "!mac-ext"]);
    }
    let held = text(list.arg("-tvzf").arg(&path))?;
    for line in held.lines() {
        ensure!(line.starts_with(['d', '-']), "unexpected archive entry {line}");
        let entry =
            roots.iter().find(|root| line.ends_with(&format!(" {root}")) || line.contains(&format!(" {root}/")));
        ensure!(entry.is_some() && !line.contains("/._"), "unexpected archive entry {line}");
    }
    if archive.contents.programs.iter().all(|p| !p.path.contains('/')) {
        ensure!(held.lines().count() == roots.len(), "unexpected entries in {}. {held}", archive.file);
    }
    for program in &archive.contents.programs {
        ensure!(
            held.lines().any(|line| line.starts_with("-rwxr-xr-x ") && line.ends_with(&format!(" {}", program.path))),
            "{} doesn't hold {} executable",
            archive.file,
            program.path
        );
    }
    Ok(path)
}

#[cfg(unix)]
pub(super) fn executable(path: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).with_context(|| format!("chmod {}", path.display()))
}

#[cfg(windows)]
pub(super) fn executable(path: &Path) -> anyhow::Result<()> {
    anyhow::bail!("package {} on a Mac or Linux", path.display())
}
