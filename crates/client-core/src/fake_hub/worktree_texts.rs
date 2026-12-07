use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use patching::Found;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{FileContents, FilePatched, FileVersion, MAX_TEXT_BYTES, TextHash};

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
    /// Reads and saves give no version, as a worker from before versions gives none.
    unversioned: bool,
    /// What a file is written whole with once it's next read, as an agent's write that a read comes in the middle of.
    after_the_next_read: HashMap<String, String>,
    /// How many of the next saves of a file meet it being written, which won't hold still for them.
    written_through_saves: HashMap<String, usize>,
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

    /// Reads and saves from now on give no version, as a worker from before versions.
    pub fn give_no_versions(&self) {
        self.0.lock().unversioned = true;
    }

    /// The next read of the file finds it as it is, and it's then written whole with `text`, so the read is of the
    /// file in the middle of an agent's write.
    pub fn write_after_the_next_read(&self, path: &str, text: &str) {
        self.0.lock().after_the_next_read.insert(path.to_string(), text.to_string());
    }

    /// The next `saves` saves of the file each meet it being written, as by an agent that writes it without pause, so
    /// each writes nothing and isn't applied, as a worker does with a file that won't hold still while it's read.
    pub fn write_through_the_next_saves(&self, path: &str, saves: usize) {
        self.0.lock().written_through_saves.insert(path.to_string(), saves);
    }

    pub(super) fn read(&self, path: &str) -> Result<Option<FileContents>, ApiError> {
        let mut texts = self.0.lock();
        if !texts.files.contains_key(path) {
            return Ok(None);
        }
        if let Some(error) = &texts.refusing_reads {
            return Err(error.clone());
        }
        let (unversioned, after) = (texts.unversioned, texts.after_the_next_read.remove(path));
        let Some(file) = texts.files.get_mut(path) else { return Ok(None) };
        let read = if file.too_big() {
            FileContents::TooBig { bytes: u64::try_from(file.text.len()).unwrap() }
        } else {
            FileContents::Text { text: file.text.clone(), version: None }
        };
        if let Some(after) = after {
            file.text = after;
        }
        Ok(Some(as_a_worker_sends(read, unversioned)))
    }

    /// A file of [`super::World::worktree_files`] as a read sends it.
    pub(super) fn read_from_world(&self, contents: FileContents) -> FileContents {
        as_a_worker_sends(contents, self.0.lock().unversioned)
    }

    /// As `worker::files::patch` saves, by the same rules. A file that isn't here isn't there, as far as a save goes.
    pub(super) fn patch(&self, path: &str, hunks: &str, made_from: &TextHash) -> Result<FilePatched, ApiError> {
        let mut texts = self.0.lock();
        if let Some(error) = &texts.refusing {
            return Err(error.clone());
        }
        if let Some(left) = texts.written_through_saves.get_mut(path).filter(|left| **left > 0) {
            *left -= 1;
            return Ok(FilePatched::NotApplied);
        }
        let file = texts
            .files
            .get_mut(path)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("{path} isn't there")))?;
        let saved = patching::save(path, file.found(), hunks, made_from)?;
        if let Some(after) = saved.write {
            file.text = after;
        }
        let mut reply = saved.reply;
        if let FilePatched::Applied { version } = &mut reply
            && texts.unversioned
        {
            *version = None;
        }
        Ok(reply)
    }
}

/// Versioned by its bytes, as a worker reads a worktree's text or image, unless it's `unversioned`, as one from before
/// versions.
fn as_a_worker_sends(mut contents: FileContents, unversioned: bool) -> FileContents {
    let bytes = match &contents {
        FileContents::Text { text, .. } => text.as_bytes(),
        FileContents::Image { data, .. } => data.as_slice(),
        FileContents::Video { .. } | FileContents::Binary | FileContents::TooBig { .. } | FileContents::Unknown => {
            return contents;
        }
    };
    let versioned = (!unversioned).then(|| FileVersion::of(bytes));
    if let FileContents::Text { version, .. } | FileContents::Image { version, .. } = &mut contents {
        *version = versioned;
    }
    contents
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
