use std::ops::Range;
use std::sync::Arc;

use gpui_kit::SharedString;

/// It has at least one side, and its hunks are in order down the file, apart from each other.
#[derive(Clone, Debug, PartialEq)]
pub struct FilePatch {
    /// Where it was, for one the change removes.
    pub(super) path: SharedString,
    pub(super) old_path: Option<SharedString>,
    pub(super) new_path: Option<SharedString>,
    pub(super) status: FileStatus,
    pub(super) binary: bool,
    pub(super) hunks: Arc<[Hunk]>,
    pub(super) added: usize,
    pub(super) removed: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Added,
    Removed,
    Modified,
    Renamed,
    Copied,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hunk {
    pub(super) old_start: u32,
    pub(super) new_start: u32,
    pub(super) lines: Vec<PatchLine>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PatchLine {
    pub kind: LineKind,
    /// Without its line ending, and with its tabs as they are.
    pub text: SharedString,
    pub no_newline: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Same,
    Removed,
    Added,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unchanged {
    pub old: Range<u32>,
    pub new_start: u32,
}

impl Unchanged {
    pub fn to_new(&self, old: u32) -> u32 {
        old - self.old.start + self.new_start
    }

    /// `None` unless `new` is one of these lines on the new side.
    pub fn to_old(&self, new: u32) -> Option<u32> {
        let old = (new + self.old.start).checked_sub(self.new_start)?;
        self.old.contains(&old).then_some(old)
    }
}

impl FilePatch {
    /// It has no lines. `from` is where it was renamed from.
    pub fn binary(path: SharedString, from: Option<SharedString>, status: FileStatus) -> Self {
        let old_path = (status != FileStatus::Added).then(|| from.unwrap_or_else(|| path.clone()));
        let new_path = (status != FileStatus::Removed).then(|| path.clone());
        Self { path, old_path, new_path, status, binary: true, hunks: Arc::from([]), added: 0, removed: 0 }
    }

    /// Up to before line `end` of the old side.
    pub fn unchanged(&self, end: u32) -> Vec<Unchanged> {
        let (mut old, mut new_start) = (1, 1);
        let mut unchanged = Vec::with_capacity(self.hunks.len() + 1);
        for hunk in self.hunks.iter() {
            unchanged.push(Unchanged { old: old..hunk.old_start(), new_start });
            (old, new_start) = (hunk.old_end(), hunk.new_end());
        }
        unchanged.push(Unchanged { old: old..end.max(old), new_start });
        unchanged
    }

    /// Where it was, for one the change removes. It's what the file is known by.
    pub fn path(&self) -> &SharedString {
        &self.path
    }

    pub fn old_path(&self) -> Option<&SharedString> {
        self.old_path.as_ref()
    }

    pub fn new_path(&self) -> Option<&SharedString> {
        self.new_path.as_ref()
    }

    pub fn status(&self) -> FileStatus {
        self.status
    }

    /// Git says only that it differs, since it isn't text.
    pub fn is_binary(&self) -> bool {
        self.binary
    }

    pub fn hunks(&self) -> &[Hunk] {
        &self.hunks
    }

    pub fn added(&self) -> usize {
        self.added
    }

    pub fn removed(&self) -> usize {
        self.removed
    }
}

impl Hunk {
    /// The hunk's first line on the old side, or for one with no lines there, the line after where they'd be.
    pub fn old_start(&self) -> u32 {
        self.old_start
    }

    pub fn new_start(&self) -> u32 {
        self.new_start
    }

    /// The line after the last it covers.
    pub fn old_end(&self) -> u32 {
        self.old_start + self.count(LineKind::Removed)
    }

    /// The line after the last it covers.
    pub fn new_end(&self) -> u32 {
        self.new_start + self.count(LineKind::Added)
    }

    pub fn lines(&self) -> &[PatchLine] {
        &self.lines
    }

    /// How many lines of `kind` the hunk has, with those both sides have.
    pub(super) fn count(&self, kind: LineKind) -> u32 {
        let lines = self.lines.iter().filter(|line| line.kind == kind || line.kind == LineKind::Same).count();
        u32::try_from(lines).unwrap_or(u32::MAX)
    }
}
