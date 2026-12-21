use std::rc::Rc;

use protocol::capability::calls::CallOutput;
use protocol::capability::calls::call::{FilePatch, Patch, PatchChange};
use protocol::capability::calls::output::FileOutcome;
use protocol::event::FileChange;

use super::files::whole;
use super::lines::Section;
use super::{diff, typed};

pub struct Patched<'a> {
    pub path: &'a str,
    pub moved_to: Option<&'a str>,
    pub does: Does,
    /// From what came back, with the file's own line numbers, or before then or where its agent didn't say, from the
    /// patch itself, without them.
    pub sections: Rc<Vec<Section>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Does {
    /// Writes a file of this many lines, which `replaced` one that was there, when what came back says so.
    Adds {
        lines: usize,
        replaced: bool,
    },
    Deletes,
    /// Changes what's in it, or only moves it, or something this build doesn't know.
    Changes,
}

impl Patched<'_> {
    pub fn label(&self) -> String {
        self.moved_to.map_or_else(|| self.path.to_string(), |to| format!("{} → {to}", self.path))
    }
}

pub fn patched<'a>(patch: &'a Patch, output: Option<&CallOutput>) -> Vec<Patched<'a>> {
    patch.files.iter().map(|file| one(file, typed::outcome(file, output))).collect()
}

fn one<'a>(file: &'a FilePatch, outcome: Option<&FileOutcome>) -> Patched<'a> {
    let returned = outcome.and_then(|outcome| match &outcome.change {
        Some(FileChange::Changed { hunks }) => Some(diff::from_hunks(hunks)),
        Some(FileChange::Created | FileChange::Unknown) | None => None,
    });
    let (does, moved_to, sections) = match &file.change {
        PatchChange::Add { content } => {
            let does = Does::Adds { lines: content.lines().count(), replaced: returned.is_some() };
            (does, None, returned.unwrap_or_else(|| vec![whole(content)]))
        }
        PatchChange::Delete => (Does::Deletes, None, Vec::new()),
        PatchChange::Update { move_to, hunks } => {
            let from_patch = || hunks.iter().map(|hunk| diff::unnumbered(&hunk.lines)).collect();
            (Does::Changes, move_to.as_deref(), returned.unwrap_or_else(from_patch))
        }
        PatchChange::Unknown => (Does::Changes, None, returned.unwrap_or_default()),
    };
    Patched { path: &file.path, moved_to, does, sections: Rc::new(sections) }
}
