use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use patching::Found;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{FileContents, FilePatched, MAX_TEXT_BYTES, TextHash};

/// Text files of the worktree that a save changes, by the worker's rules, and that a test changes as an agent writes
/// one. Every clone shares them, so a test keeps one before the hub is given the world. A read finds one here before
/// [`super::World::worktree_files`].
#[derive(Clone, Default)]
pub struct WorktreeTexts(Arc<Mutex<Texts>>);

#[derive(Default)]
struct Texts {
    files: HashMap<String, Text>,
    /// Every save is refused with it, as by a worker too old to know the request.
    refusing: Option<ApiError>,
    /// Every read of a file here is refused with it, as by a worker that doesn't answer.
    refusing_reads: Option<ApiError>,
}

struct Text {
    text: String,
    read_only: bool,
}

impl WorktreeTexts {
    /// Writes the file whole, as an agent does, keeping it read-only if it was.
    pub fn write(&self, path: &str, text: &str) {
        let mut texts = self.0.lock();
        let read_only = texts.files.get(path).is_some_and(|file| file.read_only);
        texts.files.insert(path.to_string(), Text { text: text.to_string(), read_only });
    }

    pub fn text(&self, path: &str) -> Option<String> {
        self.0.lock().files.get(path).map(|file| file.text.clone())
    }

    pub fn remove(&self, path: &str) {
        self.0.lock().files.remove(path);
    }

    pub fn make_read_only(&self, path: &str) {
        if let Some(file) = self.0.lock().files.get_mut(path) {
            file.read_only = true;
        }
    }

    /// Every save from now on is refused with `error`.
    pub fn refuse_saves(&self, error: ApiError) {
        self.0.lock().refusing = Some(error);
    }

    /// Every read of a file here from now on is refused with `error`.
    pub fn refuse_reads(&self, error: ApiError) {
        self.0.lock().refusing_reads = Some(error);
    }

    pub(super) fn read(&self, path: &str) -> Result<Option<FileContents>, ApiError> {
        let texts = self.0.lock();
        let Some(file) = texts.files.get(path) else { return Ok(None) };
        if let Some(error) = &texts.refusing_reads {
            return Err(error.clone());
        }
        Ok(Some(if file.too_big() {
            FileContents::TooBig { bytes: u64::try_from(file.text.len()).unwrap() }
        } else {
            FileContents::Text { text: file.text.clone() }
        }))
    }

    /// As `worker::files::patch` saves, by the same rule. A file that isn't here isn't there, as far as a save goes.
    pub(super) fn patch(&self, path: &str, hunks: &str, made_from: &TextHash) -> Result<FilePatched, ApiError> {
        let mut texts = self.0.lock();
        if let Some(error) = &texts.refusing {
            return Err(error.clone());
        }
        let file = texts
            .files
            .get_mut(path)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("{path} isn't there")))?;
        let saved = patching::save(path, file.found(), hunks, made_from)?;
        if let Some(after) = saved.write {
            file.text = after;
        }
        Ok(saved.reply)
    }
}

impl Text {
    /// As a save finds it, which holds only text.
    fn found(&self) -> Found<'_> {
        if self.too_big() {
            Found::TooBig
        } else {
            Found::Text { bytes: self.text.as_bytes(), read_only: self.read_only }
        }
    }

    /// As a read finds it.
    fn too_big(&self) -> bool {
        u64::try_from(self.text.len()).unwrap() > MAX_TEXT_BYTES
    }
}
