use std::fs::{self, File};
use std::io::{self, BufReader, Read as _};
use std::path::{Component, Path, PathBuf};

use zip::ZipArchive;

use super::system::{keep_mode, make_link};

#[derive(Debug, thiserror::Error)]
pub enum UnpackError {
    #[error("couldn't read the archive: {0}")]
    Archive(#[from] zip::result::ZipError),
    /// Its name is absolute, or climbs out with `..`, or a folder on its path is a link.
    #[error("the archive's entry {0:?} would land outside its folder")]
    Outside(String),
    #[error("the archive's link {name:?} points outside its folder, to {target:?}")]
    LinkOutside { name: String, target: String },
    #[error("couldn't write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
}

/// Unpacks `archive` into `into`, which mustn't exist yet. A link is made only where it points inside `into`, and
/// no entry is written where a folder on its path is a link on disk, so none reaches outside. That's checked on disk
/// rather than by name, since a file system that ignores case finds a link by a name spelt another way. What's
/// written before a refusal is left for the caller to remove.
pub(crate) fn unpack(archive: &Path, into: &Path) -> Result<(), UnpackError> {
    let writing = |path: &Path| {
        let path = path.to_path_buf();
        move |source| UnpackError::Write { path, source }
    };
    let file = File::open(archive).map_err(writing(archive))?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;
    fs::create_dir(into).map_err(writing(into))?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = entry.name().to_string();
        let parts = parts(&name).ok_or_else(|| UnpackError::Outside(name.clone()))?;
        let mut path = into.to_path_buf();
        for (at, part) in parts.iter().enumerate() {
            if at > 0 && fs::symlink_metadata(&path).is_ok_and(|found| found.is_symlink()) {
                return Err(UnpackError::Outside(name));
            }
            path.push(part);
        }
        if entry.is_dir() {
            fs::create_dir_all(&path).map_err(writing(&path))?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(writing(parent))?;
        }
        if entry.is_symlink() {
            let mut target = String::new();
            entry.read_to_string(&mut target).map_err(writing(&path))?;
            if !inside(&parts[..parts.len() - 1], &target) {
                return Err(UnpackError::LinkOutside { name, target });
            }
            make_link(Path::new(&target), &path).map_err(writing(&path))?;
            continue;
        }
        let mut file = File::options().write(true).create_new(true).open(&path).map_err(writing(&path))?;
        io::copy(&mut entry, &mut file).map_err(writing(&path))?;
        keep_mode(&file, entry.unix_mode()).map_err(writing(&path))?;
    }
    Ok(())
}

/// The parts of an entry's name, each a name that's one plain part of a path here: `None` for a name that's absolute,
/// or that has `.`, `..`, or a part this platform would read as more than a name, such as `C:` or `a\b` on Windows.
fn parts(name: &str) -> Option<Vec<String>> {
    let name = name.strip_suffix('/').unwrap_or(name);
    if name.is_empty() || name.starts_with('/') {
        return None;
    }
    name.split('/')
        .map(|part| {
            let mut components = Path::new(part).components();
            match (components.next(), components.next()) {
                (Some(Component::Normal(only)), None) if only == part => Some(part.to_string()),
                _ => None,
            }
        })
        .collect()
}

/// Whether a link in `folder`, a path of parts from the top, to `target` stays inside the top. `..` is taken only at
/// the start, where it climbs out of folders as deep as they're named, since no folder on a link's path is a link.
/// After a name it could climb out of a link that points higher than it's named, made before or after this one.
fn inside(folder: &[String], target: &str) -> bool {
    let (mut depth, mut climbing) = (folder.len(), true);
    for component in Path::new(target).components() {
        match component {
            Component::ParentDir if climbing => match depth.checked_sub(1) {
                Some(up) => depth = up,
                None => return false,
            },
            Component::Normal(_) => climbing = false,
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}
