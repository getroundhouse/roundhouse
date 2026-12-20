use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use patching::Found;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{FileContents, FilePatched, FileVersion, MAX_TEXT_BYTES, TextHash};

/// Mutable text files of a worktree that saves change by the worker's patching rules, and that a test changes as an
/// agent writes one. Every clone shares the same files.
#[derive(Clone, Default)]
pub struct WorktreeTexts(Arc<Mutex<Texts>>);

#[derive(Default)]
struct Texts {
    files: HashMap<String, Text>,
    refusing: Option<ApiError>,
    refusing_reads: Option<ApiError>,
    unversioned: bool,
    after_the_next_read: HashMap<String, String>,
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

    /// The next read finds the file as it is, and then replaces it with `text`.
    pub fn write_after_the_next_read(&self, path: &str, text: &str) {
        self.0.lock().after_the_next_read.insert(path.to_string(), text.to_string());
    }

    /// The next `saves` saves of `path` return `NotApplied` without writing.
    pub fn write_through_the_next_saves(&self, path: &str, saves: usize) {
        self.0.lock().written_through_saves.insert(path.to_string(), saves);
    }

    pub(crate) fn read(&self, path: &str) -> Result<Option<FileContents>, ApiError> {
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
            FileContents::TooBig { bytes: u64::try_from(file.text.len()).unwrap_or(u64::MAX) }
        } else {
            FileContents::Text { text: file.text.clone(), version: None }
        };
        if let Some(after) = after {
            file.text = after;
        }
        Ok(Some(as_a_worker_sends(read, unversioned)))
    }

    pub(crate) fn read_from_world(&self, contents: FileContents) -> FileContents {
        as_a_worker_sends(contents, self.0.lock().unversioned)
    }

    pub(crate) fn patch(&self, path: &str, hunks: &str, made_from: &TextHash) -> Result<FilePatched, ApiError> {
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
    fn found(&self) -> Found<'_> {
        if self.too_big() {
            Found::TooBig
        } else {
            Found::Text { bytes: self.text.as_bytes(), read_only: self.read_only }
        }
    }

    fn too_big(&self) -> bool {
        u64::try_from(self.text.len()).unwrap_or(u64::MAX) > MAX_TEXT_BYTES
    }
}
