use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// Create the folder privately before writing anything, including the list of unsent recordings.
/// On iOS this also excludes it from backups each time it's recreated after deletion.
#[derive(Clone)]
pub struct RecordingFolder {
    path: PathBuf,
    prepare: fn(&Path) -> io::Result<()>,
    options: fn() -> OpenOptions,
}

impl RecordingFolder {
    pub fn new(data_dir: &Path, prepare: fn(&Path) -> io::Result<()>, options: fn() -> OpenOptions) -> Self {
        Self { path: data_dir.join("recordings"), prepare, options }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn recording(&self, id: &str) -> io::Result<Self> {
        (self.prepare)(&self.path)?;
        let path = self.path.join(id);
        (self.prepare)(&path)?;
        Ok(Self { path, ..*self })
    }

    pub fn create(&self, name: &str) -> io::Result<File> {
        (self.options)().create_new(true).write(true).open(self.path.join(name))
    }

    pub fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        (self.prepare)(&self.path)?;
        (self.options)().create(true).append(true).open(self.path.join(name))?.write_all(bytes)
    }

    /// Replace the whole file so an interrupted write leaves the previous version readable.
    pub fn replace(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        (self.prepare)(&self.path)?;
        let file = self.path.join(name);
        let partial = file.with_extension("json.partial");
        let mut open = (self.options)().create(true).truncate(true).write(true).open(&partial)?;
        open.write_all(bytes)?;
        std::fs::rename(&partial, file)
    }

    pub fn remove_file(&self, name: &str) -> io::Result<()> {
        std::fs::remove_file(self.path.join(name)).or_else(gone_already)
    }

    pub fn delete(&self) -> io::Result<()> {
        std::fs::remove_dir_all(&self.path).or_else(gone_already)
    }
}

fn gone_already(error: io::Error) -> io::Result<()> {
    if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) }
}
