use std::fs::{DirBuilder, OpenOptions, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::Path;

const FILE_MODE: u32 = 0o600;

const DIR_MODE: u32 = 0o700;

const PROGRAM_MODE: u32 = 0o700;

/// Creates only the last component, so a missing parent stays missing.
pub fn create_dir(path: &Path) -> io::Result<()> {
    DirBuilder::new().mode(DIR_MODE).create(path)
}

/// One that's there already keeps its mode, since `ROUNDHOUSE_HOME` can point anywhere, and changing an existing
/// directory's permissions could break something unrelated.
pub fn create_dir_all(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(DIR_MODE).create(path)
}

/// A file that's there already is left as it is.
pub fn file_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.mode(FILE_MODE);
    options
}

/// As [`file_options`], for a file its user can run too.
pub fn program_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.mode(PROGRAM_MODE);
    options
}

/// Gives `path` the mode of a private file, for a file made another way than with [`file_options`], such as a copy.
pub fn restrict(path: &Path) -> io::Result<()> {
    std::fs::set_permissions(path, Permissions::from_mode(FILE_MODE))
}
