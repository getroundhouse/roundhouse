use std::path::{Path, PathBuf};

use crate::error::Error;

/// A board's file, by the folder it's in and its name without `.rs`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BoardFile {
    /// The area of the spec it's about, such as `chats`.
    pub area: String,
    /// Such as `something-went-wrong`.
    pub name: String,
}

impl BoardFile {
    /// What it's drawn by, such as `chats/something-went-wrong`, which is also its file from `design/boards`
    /// without `.rs`.
    pub fn path(&self) -> String {
        format!("{}/{}", self.area, self.name)
    }
}

/// Every board in `folder`, which is `design/boards`: each Rust file in one of its folders, in order. A file straight
/// in `folder` is the program's, and what else an area's folder holds, such as a picture, isn't a board.
pub fn found(folder: &Path) -> Result<Vec<BoardFile>, Error> {
    let mut boards = Vec::new();
    for area in entries(folder)? {
        if !area.is_dir() {
            continue;
        }
        for file in entries(&area)? {
            if file.is_file() && file.extension().is_some_and(|extension| extension == "rs") {
                let (Some(area), Some(name)) = (named(&area), named(&file)) else {
                    return Err(Error::Name { path: file });
                };
                boards.push(BoardFile { area, name });
            }
        }
    }
    boards.sort();
    Ok(boards)
}

fn entries(folder: &Path) -> Result<Vec<PathBuf>, Error> {
    let read = |source| Error::Read { path: folder.to_path_buf(), source };
    std::fs::read_dir(folder).map_err(read)?.map(|entry| Ok(entry.map_err(read)?.path())).collect()
}

/// The folder's or the file's name without `.rs`, if, with `_` for each `-`, it's a name Rust gives a module.
fn named(path: &Path) -> Option<String> {
    let name = path.file_stem()?.to_str()?;
    let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    (name.starts_with(|c: char| c.is_ascii_lowercase()) && name.chars().all(fits)).then(|| name.to_string())
}
