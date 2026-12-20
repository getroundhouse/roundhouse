use std::ffi::OsString;
use std::fs;
use std::path::Path;

use tempfile::TempDir;

use crate::error::{At, Error};
use crate::files::{CopyPath, put};
use crate::git::{Git, Settings};
use crate::notice::without_notices;
use crate::patches::PatchName;

/// `Clean`'s `diff` is against the commit before it, and empty when upstream already has the change.
pub(crate) enum CherryPick {
    Clean { diff: String },
    Conflicted(Vec<CopyPath>),
}

/// Outside the repository, so checking a read-only checkout writes nothing into it.
pub(crate) fn work_dir() -> Result<TempDir, Error> {
    tempfile::Builder::new().prefix("third-party-sync-").tempdir().at(&std::env::temp_dir())
}

/// Makes a repository at `repo`, on branch `base`.
pub(crate) fn init(git: &Git, repo: &Path) -> Result<(), Error> {
    fs::create_dir_all(repo).at(repo)?;
    git.run(Settings::Isolated, repo, ["init", "-q", "-b", "base"]).map(|_| ())
}

/// Copies `files` from `source` into `repo` with notice lines stripped.
pub(crate) fn stage_stripped(repo: &Path, source: &Path, files: &[CopyPath]) -> Result<(), Error> {
    put(source, files, repo)?;
    for path in files.iter().map(|path| path.under(repo)) {
        if fs::symlink_metadata(&path).at(&path)?.is_file()
            && let Some(text) = without_notices(&fs::read(&path).at(&path)?)
        {
            fs::write(&path, text).at(&path)?;
        }
    }
    Ok(())
}

/// Commits the current working tree of `repo` as `message`.
pub(crate) fn commit_all(git: &Git, repo: &Path, message: &str) -> Result<(), Error> {
    // Forced, since what upstream keeps in git is what's committed here, whatever its own ignore files say.
    git.run(Settings::Isolated, repo, ["add", "-A", "--force"])?;
    git.run(Settings::Isolated, repo, ["commit", "-q", "--allow-empty", "-m", message]).map(|_| ())
}

/// Stripped of notice lines, as all that's on `repo`'s branch.
pub(crate) fn committed(git: &Git, repo: &Path, source: &Path, files: &[CopyPath], message: &str) -> Result<(), Error> {
    git.run(Settings::Isolated, repo, ["rm", "-rfq", "--ignore-unmatch", "."])?;
    stage_stripped(repo, source, files)?;
    commit_all(git, repo, message)
}

pub(crate) fn head(git: &Git, repo: &Path) -> Result<String, Error> {
    Ok(git.run(Settings::Isolated, repo, ["rev-parse", "HEAD"])?.trim().to_string())
}

/// Binary changes included.
pub(crate) fn diff_from(git: &Git, repo: &Path, rev: &str) -> Result<String, Error> {
    git.run(Settings::Isolated, repo, ["diff", "--binary", rev, "HEAD"])
}

/// Applies the patch with no fuzz, and commits it only when it's applied forward.
pub(crate) fn apply_exact(
    git: &Git,
    repo: &Path,
    name: &PatchName,
    patch_file: &Path,
    reverse: bool,
) -> Result<(), Error> {
    let mut args: Vec<OsString> = ["apply", "--index", "--whitespace=nowarn"].map(OsString::from).into();
    if reverse {
        args.push("-R".into());
    }
    args.push(patch_file.as_os_str().to_os_string());
    let output = git.output(Settings::Isolated, repo, &args, None)?;
    if !output.status.success() {
        return Err(Error::PatchDrifted(name.clone()));
    }
    if !reverse {
        git.run(Settings::Isolated, repo, ["commit", "-q", "--allow-empty", "-m", name.as_str()])?;
    }
    Ok(())
}

/// Reverses `patches` from last to first in one `git apply` call on the working tree (no index or commits), falling
/// back one-by-one on failure to name the patch that drifted.
pub(crate) fn reverse_all(
    git: &Git,
    repo: &Path,
    copy: &Path,
    touched: &[CopyPath],
    dir: &Path,
    patches: &[PatchName],
) -> Result<(), Error> {
    if patches.is_empty() {
        return Ok(());
    }
    let mut args: Vec<OsString> = ["apply", "--whitespace=nowarn", "-R"].map(OsString::from).into();
    args.extend(patches.iter().rev().map(|name| name.path_in(dir).into_os_string()));
    if git.output(Settings::Isolated, repo, &args, None)?.status.success() {
        return Ok(());
    }
    // The multi-patch call may have applied earlier patches before failing; reset cleanly and name the drifted patch.
    for entry in fs::read_dir(repo).at(repo)? {
        let entry = entry.at(repo)?;
        if entry.file_name() == ".git" {
            continue;
        }
        let path = entry.path();
        if entry.file_type().at(&path)?.is_dir() {
            fs::remove_dir_all(&path).at(&path)?;
        } else {
            fs::remove_file(&path).at(&path)?;
        }
    }
    stage_stripped(repo, copy, touched)?;
    for name in patches.iter().rev() {
        let args = [
            OsString::from("apply"),
            OsString::from("--whitespace=nowarn"),
            OsString::from("-R"),
            name.path_in(dir).into_os_string(),
        ];
        if !git.output(Settings::Isolated, repo, &args, None)?.status.success() {
            return Err(Error::PatchDrifted(name.clone()));
        }
    }
    Ok(())
}

/// Keeps an empty commit when upstream already made the same change.
pub(crate) fn cherry_pick(git: &Git, repo: &Path, commit: &str) -> Result<CherryPick, Error> {
    let args = ["cherry-pick", "--keep-redundant-commits", commit].map(OsString::from);
    let output = git.output(Settings::Isolated, repo, &args, None)?;
    if output.status.success() {
        return Ok(CherryPick::Clean { diff: diff_from(git, repo, "HEAD~")? });
    }
    let unmerged = git.run(Settings::Isolated, repo, ["diff", "-z", "--name-only", "--diff-filter=U"])?;
    let conflicts: Vec<CopyPath> = unmerged.split('\0').filter(|path| !path.is_empty()).map(CopyPath::new).collect();
    if conflicts.is_empty() {
        return Err(Error::Unmerged(String::from_utf8_lossy(&output.stderr).trim().to_string()));
    }
    Ok(CherryPick::Conflicted(conflicts))
}
