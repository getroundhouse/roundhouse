use std::path::{Component, Path, PathBuf};
use std::{fs, io};

use uuid::Uuid;

#[cfg(unix)]
fn protected(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    meta.permissions().mode() & 0o777 == 0o700
}

#[cfg(windows)]
fn protected(_: &fs::Metadata) -> bool {
    true
}

fn private(path: &Path) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if !meta.is_dir() || !protected(&meta) {
        return Err(io::Error::other(format!(
            "Choose a private folder. Only you should have access to {}.",
            path.display()
        )));
    }
    Ok(())
}

pub(super) fn available(root: &Path) -> io::Result<()> {
    workspaces(root, None)?;
    private(&root.join("clones"))
}

pub(super) fn workspaces(root: &Path, default: Option<&Path>) -> io::Result<PathBuf> {
    if let Some(workspaces) = default {
        prepare_root(root)?;
        prepare_workspaces(root, workspaces)?;
        return Ok(workspaces.to_owned());
    }
    if !root.is_dir() {
        return Err(io::Error::other(format!(
            "Reconnect the drive containing {} or choose another folder.",
            root.display()
        )));
    }
    private(&root.join("tmp"))?;
    let path = root.join("workspaces");
    if !path.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("Choose a folder where workspaces is a directory."));
    }
    Ok(path)
}

fn prepare_root(root: &Path) -> io::Result<()> {
    if root.is_dir() {
        return Ok(());
    }
    if root.parent() == Some(Path::new("/Volumes")) {
        return Err(io::Error::other("Reconnect the drive to the hub computer."));
    }
    ensure(root)
}

fn prepare_workspaces(root: &Path, workspaces: &Path) -> io::Result<()> {
    let temporary = root.join("tmp");
    ensure(&temporary)?;
    private(&temporary)?;
    ensure(workspaces)
}

pub(super) fn clones(path: &Path, create: bool) -> io::Result<()> {
    if create {
        ensure(path)?;
    }
    private(path)
}

fn ensure(path: &Path) -> io::Result<()> {
    match private_files::create_dir(path) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        result => result,
    }
}

fn probe(dir: &Path) -> io::Result<()> {
    let file = dir.join(format!(".roundhouse-{}", Uuid::new_v4()));
    private_files::file_options().create_new(true).write(true).open(&file)?;
    fs::remove_file(file)
}

pub(super) fn check(root: &Path, default_workspaces: Option<&Path>) -> io::Result<()> {
    if !root.is_absolute() || root.components().any(|p| p == Component::ParentDir) {
        return Err(io::Error::other("Enter a full path on the hub computer without ‘..’."));
    }
    if !root.try_exists()? && root.parent().is_none_or(|p| !p.is_dir()) {
        return Err(io::Error::other("Reconnect the drive or choose a folder whose parent already exists."));
    }
    let standard = root.join("workspaces");
    let chosen = default_workspaces.unwrap_or(&standard);
    let write = || {
        prepare_root(root)?;
        clones(&root.join("clones"), true)?;
        prepare_workspaces(root, chosen)?;
        if default_workspaces.is_none() {
            workspaces(root, None)?;
        }
        probe(root)?;
        probe(chosen)?;
        probe(&root.join("clones"))?;
        probe(&root.join("tmp"))
    };
    write().map_err(|e: io::Error| io::Error::other(format!("Can’t write to {}. {e}", root.display())))
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    use super::*;

    #[test]
    fn checking_a_folder_never_takes_over_shared_or_linked_directories() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("other");
        fs::create_dir(&other).unwrap();
        let root = dir.path().join("drive");
        fs::create_dir(&root).unwrap();
        let clones = root.join("clones");
        fs::create_dir(&clones).unwrap();
        fs::set_permissions(&clones, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(check(&root, None).is_err());
        assert_eq!(clones.metadata().unwrap().permissions().mode() & 0o777, 0o755);
        fs::remove_dir(&clones).unwrap();
        for part in ["clones", "tmp", "workspaces"] {
            let link = root.join(part);
            symlink(&other, &link).unwrap();
            assert!(check(&root, None).is_err());
            fs::remove_file(link).unwrap();
        }
        check(&root, None).unwrap();
        assert_eq!(fs::read_dir(&root).unwrap().count(), 3);
        assert!(protected(&clones.metadata().unwrap()));
        assert!(protected(&root.join("tmp").metadata().unwrap()));
        assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
    }
}
