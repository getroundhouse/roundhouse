//! What's typed in a file's lines is `client_core`'s `UnsavedEdit`, which says what to do with each thing that
//! happens. This gives it what's typed, read and answered, and does what it says: sends the saves, makes the merges
//! off the main thread and puts them in, and reads the file.

use client_core::ClientError;
use client_core::unsaved_edit::{Choice, Merge, State, Step, Steps, Ticket, ToMerge, ToSave, UnsavedEdit};
use code_view::{CodeView, CodeViewEvent, Lines, Replacement};
use gpui_kit::{AppContext as _, Context, Entity, EventEmitter, Subscription, Task, Window};
use protocol::model::FilePatched;

use super::FileView;
use super::preview::{is_drawing, is_markdown};

/// A file's lines, which the person types in, with what's typed.
pub(super) struct Editing {
    pub(super) lines: Entity<CodeView>,
    pub(super) edit: UnsavedEdit,
    /// Waiting for the reply to the save that's out.
    saving: Option<Task<()>>,
    /// Told once nothing's left to save that can be, as quitting asked.
    finished: Option<flume::Sender<()>>,
    /// A merge being made off the main thread. A newer one drops it.
    merging: Option<Task<()>>,
    /// How the edit stood when the pane was last told, so it's told only as that changes.
    stood: Stood,
    _typing: Subscription,
}

/// The pane can leave the file once the save succeeds. Typing or a blocked save cancels the pending move.
pub enum FileViewEvent {
    /// The person chose Diff, which may have to wait for a save.
    Diff,
    /// What's typed is saved now.
    Saved,
    /// What's typed can't be saved until the person chooses.
    Blocked,
    /// The person typed in the lines.
    Typed,
}

/// Whether the file can be left for another, or for none, as asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    Now,
    /// Once what's typed is saved, which [`FileViewEvent::Saved`] says.
    Later,
    /// What's typed can't be saved, so the file stays shown.
    Kept,
}

/// What the pane is told of how the edit stands. The states between, such as a refused save's file read again and
/// merged, are told nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stood {
    Saved,
    Blocked,
    Between,
}

impl Stood {
    fn of(state: State<'_>) -> Self {
        match state {
            State::Saved => Stood::Saved,
            State::Blocked(_) => Stood::Blocked,
            State::NotSaved | State::Saving => Stood::Between,
        }
    }
}

impl EventEmitter<FileViewEvent> for FileView {}

impl FileView {
    /// The lines of a file read for the first time, which the person types in.
    pub(super) fn lines_to_type_in(&self, lines: Lines, window: &mut Window, cx: &mut Context<Self>) -> Editing {
        let viewer = crate::long_lines::viewer(window, cx);
        let typing = cx.subscribe(&viewer, |t, _, event: &CodeViewEvent, cx| t.lines_say(*event, cx));
        let edit = UnsavedEdit::new(lines.text());
        viewer.update(cx, |viewer, cx| {
            if !self.outside() {
                crate::file_comments::Comments::install_file(&self.comments, viewer, cx);
            }
            viewer.set_editable(!self.outside(), window, cx);
            viewer.show(lines, window, cx);
        });
        Editing {
            lines: viewer,
            edit,
            saving: None,
            finished: None,
            merging: None,
            stood: Stood::Saved,
            _typing: typing,
        }
    }

    /// How what's typed stands, while the file's lines show.
    pub(super) fn typed(&self) -> Option<State<'_>> {
        Some(self.contents.editing()?.edit.state())
    }

    /// Asks to leave the file for another, or for none, which saves what's typed first, as the keyboard leaving does,
    /// since closing the tab or choosing a row in Changes may not take the keyboard from the lines first.
    pub fn leave(&mut self, cx: &mut Context<Self>) -> Leaving {
        self.keyboard_left(cx);
        match self.typed() {
            None | Some(State::Saved) => Leaving::Now,
            Some(State::Blocked(_)) => Leaving::Kept,
            Some(State::NotSaved | State::Saving) => Leaving::Later,
        }
    }

    /// Saves what's typed as the app quits. The receiver hears once nothing's left to save that can be.
    pub fn finish(&mut self, cx: &mut Context<Self>) -> Option<flume::Receiver<()>> {
        let editing = self.contents.editing_mut()?;
        let (finished, heard) = flume::bounded(1);
        editing.finished = Some(finished);
        let steps = editing.edit.finish();
        self.follow(steps, cx);
        Some(heard)
    }

    /// ⌘S.
    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        self.tell_the_edit(cx, UnsavedEdit::save);
    }

    /// The keyboard left the lines, or they're drawn no more, as when a Markdown file's rendering is chosen.
    pub(super) fn keyboard_left(&mut self, cx: &mut Context<Self>) {
        self.tell_the_edit(cx, UnsavedEdit::keyboard_left);
    }

    pub(super) fn choose(&mut self, choice: Choice, cx: &mut Context<Self>) {
        self.tell_the_edit(cx, |edit| edit.choose(choice));
    }

    fn lines_say(&mut self, event: CodeViewEvent, cx: &mut Context<Self>) {
        match event {
            CodeViewEvent::Edited => {
                let Some(editing) = self.contents.editing_mut() else { return };
                let steps = editing.edit.typed(editing.lines.read(cx).text());
                cx.emit(FileViewEvent::Typed);
                self.follow(steps, cx);
            }
            CodeViewEvent::KeyboardLeft => self.keyboard_left(cx),
        }
    }

    fn tell_the_edit(&mut self, cx: &mut Context<Self>, tell: impl FnOnce(&mut UnsavedEdit) -> Steps) {
        let Some(editing) = self.contents.editing_mut() else { return };
        let steps = tell(&mut editing.edit);
        self.follow(steps, cx);
    }

    /// Does what the edit says, tells the pane once it's saved or blocked, and says whether the lines can go for what a
    /// read says in their place.
    pub(super) fn follow(&mut self, steps: Steps, cx: &mut Context<Self>) -> bool {
        let mut let_go = false;
        for step in steps {
            match step {
                Step::Save(to_save) => self.send(to_save, cx),
                Step::Merge(to_merge) => self.merge(to_merge, cx),
                Step::Read(ticket) => self.read_with(Some(ticket), cx),
                Step::LetGo => let_go = true,
                Step::Finished => {
                    if let Some(finished) = self.contents.editing_mut().and_then(|editing| editing.finished.take()) {
                        let _ = finished.send(());
                    }
                }
            }
        }
        if let Some(editing) = self.contents.editing_mut() {
            let stood = Stood::of(editing.edit.state());
            if std::mem::replace(&mut editing.stood, stood) != stood {
                match stood {
                    Stood::Saved => cx.emit(FileViewEvent::Saved),
                    Stood::Blocked => cx.emit(FileViewEvent::Blocked),
                    Stood::Between => {}
                }
            }
        }
        cx.notify();
        let_go
    }

    fn send(&mut self, to_save: ToSave, cx: &mut Context<Self>) {
        let Some(path) = self.file.clone() else { return };
        let ticket = to_save.ticket();
        let reply = self.hub.save_edit(&self.workspace_id, path, to_save);
        let Some(editing) = self.contents.editing_mut() else { return };
        editing.saving = Some(cx.spawn(async move |this, cx| {
            let answer = reply.recv().await;
            let _ = this.update(cx, |t, cx| t.saved(ticket, answer, cx));
        }));
    }

    fn saved(&mut self, ticket: Ticket, answer: Result<FilePatched, ClientError>, cx: &mut Context<Self>) {
        let Some(editing) = self.contents.editing_mut() else { return };
        editing.saving = None;
        // The file holds what was saved, so a summary that says so costs no read. Any other answer reads the file.
        let saved = match &answer {
            Ok(FilePatched::Applied { version }) => Some(version.clone()),
            Ok(FilePatched::AppliedOverChanges | FilePatched::NotApplied | FilePatched::Unknown) | Err(_) => None,
        };
        let steps = editing.edit.saved(ticket, answer);
        if let Some(version) = saved {
            self.following.shows(version);
        }
        self.follow(steps, cx);
        // A Markdown file's rendering and a drawing's picture are of the file as it's read.
        if self.path().is_some_and(|path| is_markdown(path) || is_drawing(path)) {
            self.read(cx);
        }
    }

    /// Makes the merge off the main thread, with the edits that put it in the lines.
    fn merge(&mut self, to_merge: ToMerge, cx: &mut Context<Self>) {
        let window = self.window;
        let Some(editing) = self.contents.editing_mut() else { return };
        editing.merging = Some(cx.spawn(async move |this, cx| {
            let made = cx.background_spawn(async move {
                let merge = to_merge.made();
                let put_in = merge.merged().map(|merged| Replacement::between(merge.edited(), merged.to_string()));
                (merge, put_in)
            });
            let (merge, put_in) = made.await;
            let _ = cx.update_window(window, |_, window, cx| {
                let _ = this.update(cx, |t, cx| t.merged(merge, put_in, window, cx));
            });
        }));
    }

    fn merged(&mut self, merge: Merge, put_in: Option<Replacement>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.contents.editing_mut() else { return };
        editing.merging = None;
        let landed = editing.edit.merged(merge);
        if landed.put_in
            && let Some(put_in) = put_in
        {
            editing.lines.update(cx, |lines, cx| lines.put_in(put_in, window, cx));
        }
        // A read the edit drops, as older than a save answered since, or for a choice made meanwhile, isn't what shows.
        if let Some(read) = landed.read {
            self.following.shows(read.version);
        }
        self.follow(landed.then, cx);
    }
}
