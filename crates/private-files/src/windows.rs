use std::fs::OpenOptions;
use std::io;
use std::path::Path;

pub fn create_dir(path: &Path) -> io::Result<()> {
    std::fs::create_dir(path)
}

pub fn create_dir_all(path: &Path) -> io::Result<()> {
    std::fs::create_dir_all(path)
}

pub fn file_options() -> OpenOptions {
    OpenOptions::new()
}

/// Windows runs a file by its name's extension.
pub fn program_options() -> OpenOptions {
    OpenOptions::new()
}

/// Nothing, since a file this process has just made has only the permissions it takes from its folder. A copy there
/// doesn't take its file's permissions.
pub fn restrict(_path: &Path) -> io::Result<()> {
    Ok(())
}
