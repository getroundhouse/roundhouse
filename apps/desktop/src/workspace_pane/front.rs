use gpui_kit::base::TextSelection;
use gpui_kit::{Context, Window};

use super::{Next, Opened, PaneEvent, Showing, WorkspacePane};
use crate::all_files::AllFiles;
use crate::file_diff::FileDiff;

impl WorkspacePane {
    pub fn showing(&self) -> Showing {
        if self.subagents.in_front() {
            return Showing::Subagent;
        }
        if self.proposals.in_front() {
            return Showing::Proposal;
        }
        let tab = self.diff.as_ref().and_then(|diff| diff.tab.as_ref());
        if tab.is_some_and(|tab| tab.in_front) {
            Showing::File
        } else if self.terminal_in_front().is_some() {
            Showing::Terminal
        } else {
            Showing::Chat
        }
    }

    /// The only way any of them comes to the front, so what's read and what has focus always follow what's drawn. A
    /// pane behind the one on screen can change what it has in front too, such as when a terminal in it ends.
    pub(super) fn bring_to_front(&mut self, front: Showing, cx: &mut Context<Self>) {
        if let Some(diff) = &mut self.diff {
            diff.drop_pending_link();
            if let Some(tab) = &mut diff.tab {
                tab.in_front = front == Showing::File;
            }
            // All files marks the file the tab shows once it's in front, rather than a folder a link opened.
            if front == Showing::File {
                diff.all_files.update(cx, AllFiles::unmark_folder);
            }
        }
        self.subagents.set_in_front(front == Showing::Subagent);
        self.proposals.set_in_front(front == Showing::Proposal);
        if front != Showing::Terminal {
            self.terminals.set_in_front(None);
        }
        // The chat is read only while it's in front, and is dictated to only while its composer is.
        self.showing_changed(cx);
        cx.emit(PaneEvent::Showing);
        cx.notify();
    }

    /// Tells each transcript, and the chat's queue, whether it's on screen, so what the app shows of GitHub is what's
    /// on screen.
    pub(super) fn transcripts_shown(&self, cx: &mut Context<Self>) {
        let (drawn, showing) = (self.drawn(), self.showing());
        for (id, chat) in &self.chats {
            if let Some((transcript, _)) = &chat.transcript {
                let shown = drawn && showing == Showing::Chat && self.active.as_ref() == Some(id);
                let proposal = drawn && showing == Showing::Proposal && self.proposals.tab_chat() == Some(id);
                let handing_off = self.start.is_some() && self.active.as_ref() == Some(id);
                let talking = self.talking.as_ref().is_some_and(|talking| &talking.chat == id);
                transcript.update(cx, |t, cx| {
                    t.set_shown(shown, cx);
                    t.set_reading(shown || proposal || handing_off || talking, cx);
                });
            }
        }
        if let Some(transcript) = self.subagents.transcript() {
            let shown = drawn && showing == Showing::Subagent;
            transcript.update(cx, |t, cx| {
                t.set_shown(shown, cx);
                t.set_reading(shown, cx);
            });
        }
        // The composer and its queue are drawn under the chat.
        if self.composer_links.set_shown(drawn && showing == Showing::Chat) {
            // What it draws next is what it shows.
            cx.notify();
        }
    }

    /// Copies what's selected in what's showing, once a text box with nothing selected lets the action go on. What the
    /// kit has selected, such as a command asked about in the composer's place, goes on to the window's root, which
    /// copies it.
    pub fn copy_showing(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !TextSelection::selected_text(window, cx).trim().is_empty() {
            cx.propagate();
            return;
        }
        match self.showing() {
            Showing::Chat => match self.transcript() {
                Some(transcript) => transcript.update(cx, |t, cx| t.copy_selection(cx)),
                None => cx.propagate(),
            },
            Showing::Subagent => match self.subagents.transcript().cloned() {
                Some(transcript) => transcript.update(cx, |t, cx| t.copy_selection(cx)),
                None => cx.propagate(),
            },
            Showing::File => {
                match self.diff.as_ref().filter(|_| matches!(self.file_tab_opened(), Some(Opened::Diff { .. }) | None))
                {
                    Some(diff) => diff.file.update(cx, FileDiff::copy_selection),
                    None => cx.propagate(),
                }
            }
            // The page copies what's selected of it while it has focus, which a press on its text gives it.
            Showing::Proposal => cx.propagate(),
            Showing::Terminal => match self.view_in_front().cloned() {
                Some(terminal) => terminal.update(cx, |t, cx| t.copy_selection(cx)),
                None => cx.propagate(),
            },
        }
    }

    pub(super) fn show_next(&mut self, cx: &mut Context<Self>) {
        let ready = match &self.showing_next {
            Some(Next::Chat(id, ..)) => self.open_chats().any(|s| &s.id == id),
            Some(Next::Terminal(id)) => self.shown.terminals().iter().any(|open| &open.id == id),
            None => false,
        };
        match self.showing_next.take_if(|_| ready) {
            Some(Next::Chat(id, proposal)) => self.activate_at(id, proposal, cx),
            Some(Next::Terminal(id)) => self.show_terminal(id, cx),
            None => {}
        }
    }
}
