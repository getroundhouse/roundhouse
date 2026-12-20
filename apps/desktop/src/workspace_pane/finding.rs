//! Find looks in a file's lines while the file tab shows them, a file's or its diff's, and in the chat while it shows.

use client_transcript::Transcript;
use code_view::CodeView;
use gpui_kit::{App, Context, Entity, Window};

use super::WorkspacePane;
use super::file_tab::Opened;
use super::pane::Showing;
use crate::file_diff::FileDiff;

enum FoundIn {
    Chat(Entity<Transcript>),
    Lines(Entity<CodeView>),
    Diff(Entity<FileDiff>),
}

impl WorkspacePane {
    /// Nothing is found in a picture, a rendered Markdown file, a terminal, the subagent tab or a proposal.
    fn found_in(&self, cx: &App) -> Option<FoundIn> {
        match self.showing() {
            Showing::Chat => self.transcript().map(FoundIn::Chat),
            Showing::File if self.file_tab_opened() == Some(Opened::File) => {
                self.diff.as_ref()?.viewer.read(cx).lines_shown(cx).map(FoundIn::Lines)
            }
            Showing::File => {
                let diff = &self.diff.as_ref()?.file;
                diff.read(cx).shows_lines(cx).then(|| FoundIn::Diff(diff.clone()))
            }
            Showing::Subagent | Showing::Terminal | Showing::Proposal => None,
        }
    }

    pub fn can_find(&self, cx: &App) -> bool {
        self.found_in(cx).is_some()
    }

    /// Opens the find bar over what's showing, or brings the keyboard back to it.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.found_in(cx) {
            Some(FoundIn::Chat(transcript)) => transcript.update(cx, |t, cx| t.open_find(window, cx)),
            Some(FoundIn::Lines(lines)) => lines.update(cx, |lines, cx| lines.find(window, cx)),
            Some(FoundIn::Diff(diff)) => diff.update(cx, |diff, cx| diff.find(window, cx)),
            None => {}
        }
    }

    pub fn find_next(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        match self.found_in(cx) {
            Some(FoundIn::Chat(transcript)) => transcript.update(cx, |t, cx| t.find_next(forward, window, cx)),
            Some(FoundIn::Lines(lines)) => lines.update(cx, |lines, cx| lines.find_next(forward, window, cx)),
            Some(FoundIn::Diff(diff)) => diff.update(cx, |diff, cx| diff.find_next(forward, window, cx)),
            None => {}
        }
    }
}
