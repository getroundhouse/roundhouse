use std::collections::{HashMap, HashSet};
use std::io::{self, Write as _};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::{fmt, fs};

use parking_lot::{Mutex, MutexGuard};
use protocol::client::ApiError;
use tracing::{info, warn};

use super::{LoginFile, LoginSecret, Stored};
use crate::error::internal;
use crate::lasting;

enum Backing {
    Disk(PathBuf),
    #[cfg_attr(not(any(test, feature = "testing")), expect(dead_code, reason = "constructed only in tests"))]
    Memory(Mutex<HashMap<LoginFile, Vec<u8>>>),
}

/// Synchronous, and only used off the async threads.
pub(crate) struct LoginFiles<S> {
    backing: Backing,
    /// A `parking_lot` lock held through file syncs and a synced commit of the rows that name the files, which is
    /// right only because it's only taken off the async threads, as the store's locks are, and guards nothing in
    /// memory.
    one_at_a_time: Mutex<()>,
    secret: PhantomData<S>,
}

impl<S: LoginSecret> LoginFiles<S> {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self { backing: Backing::Disk(data_dir.join(S::DIR)), one_at_a_time: Mutex::new(()), secret: PhantomData }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn in_memory() -> Self {
        Self {
            backing: Backing::Memory(Mutex::new(HashMap::new())),
            one_at_a_time: Mutex::new(()),
            secret: PhantomData,
        }
    }

    /// Locks the files until what this returns is dropped, so no connect, disconnect or tidying finds another half
    /// done.
    pub(crate) fn lock(&self) -> Locked<'_, S> {
        Locked { files: self, _one_at_a_time: self.one_at_a_time.lock() }
    }
}

pub(crate) struct Locked<'a, S> {
    files: &'a LoginFiles<S>,
    _one_at_a_time: MutexGuard<'a, ()>,
}

impl<S: LoginSecret> Locked<'_, S> {
    pub(crate) fn read(&self, file: &LoginFile) -> io::Result<Stored<S>> {
        let bytes = match &self.files.backing {
            Backing::Disk(dir) => match fs::read(dir.join(file.as_str())) {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Stored::Nothing),
                Err(e) => return Err(e),
            },
            Backing::Memory(files) => match files.lock().get(file) {
                Some(bytes) => bytes.clone(),
                None => return Ok(Stored::Nothing),
            },
        };
        if bytes.is_empty() { Ok(Stored::Nothing) } else { S::from_bytes(bytes) }
    }

    /// A file that can't be read is said and passed over, so one row's file doesn't stop another's login being
    /// connected.
    pub(crate) fn holding<Id: fmt::Display>(
        &self,
        rows: impl IntoIterator<Item = (Id, LoginFile)>,
        secret: &S,
    ) -> Option<Id>
    where
        S: PartialEq,
    {
        let dir = self.label();
        for (id, file) in rows {
            match self.read(&file) {
                Ok(Stored::Secret(read)) if read == *secret => return Some(id),
                Ok(_) => {}
                Err(e) => {
                    warn!(
                        name: "login.secret_unread",
                        %id,
                        %dir,
                        error = %e,
                        "Couldn't read a secret the hub holds"
                    );
                }
            }
        }
        None
    }

    /// The file lasts through a power cut before the row is written, so a row never names a file that isn't there. A
    /// file `write_row` fails to name is let go of, and the one it would have replaced is kept.
    pub(crate) fn connect<T>(
        &self,
        secret: &S,
        write_row: impl FnOnce(&LoginFile) -> Result<(T, Option<LoginFile>), ApiError>,
    ) -> Result<T, ApiError> {
        let file = LoginFile::new();
        self.write(&file, secret).map_err(|e| {
            self.let_go(&file);
            internal(format!("couldn't keep the secret: {e}"))
        })?;
        let (written, replaced) = write_row(&file).inspect_err(|_| self.let_go(&file))?;
        if let Some(replaced) = replaced {
            self.let_go(&replaced);
        }
        Ok(written)
    }

    /// Replaces the secret in `file`, for one that takes the place of the only one that works, as a sign-in's renewed
    /// tokens do, since GitHub revokes the old as it gives the new. A new file is renamed over it, so whatever stops
    /// the hub leaves one whole.
    pub(crate) fn replace(&self, file: &LoginFile, secret: &S) -> io::Result<()> {
        match &self.files.backing {
            Backing::Disk(dir) => {
                let beside = dir.join(format!("{}.partial", file.as_str()));
                match fs::remove_file(&beside) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    removed => removed?,
                }
                let handle = private_files::file_options().write(true).create_new(true).open(&beside)?;
                write_lasting(handle, secret)?;
                fs::rename(&beside, dir.join(file.as_str()))?;
                lasting::sync_dir(dir)
            }
            Backing::Memory(files) => {
                files.lock().insert(file.clone(), secret.to_bytes()?);
                Ok(())
            }
        }
    }

    /// The file goes first, and lasts through a power cut, so nothing that stops the hub between the two brings the
    /// secret back.
    pub(crate) fn disconnect<T>(
        &self,
        file: &LoginFile,
        clear_row: impl FnOnce() -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        self.remove(file).map_err(|e| internal(format!("couldn't forget the secret: {e}")))?;
        clear_row()
    }

    /// The row goes first, so a hub that stops between the two leaves a file no row names, which goes as it next
    /// starts.
    pub(crate) fn unname<T>(
        &self,
        write_row: impl FnOnce() -> Result<(T, Option<LoginFile>), ApiError>,
    ) -> Result<T, ApiError> {
        let (written, named) = write_row()?;
        if let Some(named) = named {
            self.let_go(&named);
        }
        Ok(written)
    }

    /// `named` has `None` for a row that names a file but doesn't hold it. Rows are cleared before files go, so a row
    /// is cleared even when a file can't be. A file only a newer build reads, or one that can't be read, is left with
    /// its row.
    pub(crate) fn tidy<Id: fmt::Display>(
        &self,
        named: Vec<(Id, Option<LoginFile>)>,
        mut clear_row: impl FnMut(&Id) -> Result<(), ApiError>,
    ) -> Result<(), ApiError> {
        let dir = self.label();
        let mut kept = HashSet::new();
        for (id, file) in named {
            let held = match &file {
                Some(file) => self.read(file),
                None => Ok(Stored::Nothing),
            };
            match (file, held) {
                (Some(file), Ok(Stored::Secret(_))) => {
                    kept.insert(file);
                }
                (Some(file), Ok(Stored::Newer)) => {
                    info!(
                        name: "login.newer_kept",
                        %id,
                        %dir,
                        "Kept a secret the hub holds, in a form a newer build wrote"
                    );
                    kept.insert(file);
                }
                (Some(file), Err(e)) => {
                    warn!(
                        name: "login.secret_unread",
                        %id,
                        %dir,
                        error = %e,
                        "Couldn't read a secret the hub holds"
                    );
                    kept.insert(file);
                }
                (None, _) | (Some(_), Ok(Stored::Nothing)) => {
                    info!(
                        name: "login.secret_gone",
                        %id,
                        %dir,
                        "A secret the hub held is gone"
                    );
                    clear_row(&id)?;
                }
            }
        }
        self.remove_all_but(&kept).map_err(|e| internal(format!("couldn't let go of the files in {dir}: {e}")))
    }

    fn label(&self) -> String {
        match &self.files.backing {
            Backing::Disk(dir) => dir.display().to_string(),
            Backing::Memory(_) => format!("in-memory:{}", S::DIR),
        }
    }

    fn write(&self, file: &LoginFile, secret: &S) -> io::Result<()> {
        match &self.files.backing {
            Backing::Disk(dir) => {
                lasting::create_dir_all(dir)?;
                let handle =
                    private_files::file_options().write(true).create_new(true).open(dir.join(file.as_str()))?;
                write_lasting(handle, secret)?;
                lasting::sync_dir(dir)
            }
            Backing::Memory(files) => {
                files.lock().insert(file.clone(), secret.to_bytes()?);
                Ok(())
            }
        }
    }

    fn remove(&self, file: &LoginFile) -> io::Result<()> {
        match &self.files.backing {
            Backing::Disk(dir) => {
                match fs::remove_file(dir.join(file.as_str())) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                    removed => removed?,
                }
                lasting::sync_dir(dir)
            }
            Backing::Memory(files) => {
                files.lock().remove(file);
                Ok(())
            }
        }
    }

    /// One that can't be removed is left for [`Locked::tidy`] as the hub next starts.
    fn let_go(&self, file: &LoginFile) {
        if let Err(e) = self.remove(file) {
            let dir = self.label();
            warn!(
                name: "login.not_let_go",
                %dir,
                error = %e,
                "Couldn't let go of a secret's file no row names, which goes as the hub next starts"
            );
        }
    }

    fn remove_all_but(&self, kept: &HashSet<LoginFile>) -> io::Result<()> {
        match &self.files.backing {
            Backing::Disk(dir) => {
                let entries = match fs::read_dir(dir) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                    entries => entries?,
                };
                let mut removed = false;
                for entry in entries {
                    let entry = entry?;
                    let named = entry.file_name().to_str().and_then(LoginFile::parse);
                    if entry.file_type()?.is_file() && !named.is_some_and(|file| kept.contains(&file)) {
                        fs::remove_file(entry.path())?;
                        removed = true;
                    }
                }
                if removed {
                    lasting::sync_dir(dir)?;
                }
                Ok(())
            }
            Backing::Memory(files) => {
                files.lock().retain(|file, _| kept.contains(file));
                Ok(())
            }
        }
    }
}

fn write_lasting<S: LoginSecret>(mut handle: fs::File, secret: &S) -> io::Result<()> {
    handle.write_all(&secret.to_bytes()?)?;
    handle.sync_all()
}
