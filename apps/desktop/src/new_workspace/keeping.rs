//! The hub keeps what's in the pane as one record, files and all, so it's there after the app restarts,
//! and in every client. Quitting loses only what the hub hasn't had yet.

use std::collections::HashSet;

use client_core::{CameBack, DraftChange, DraftKey, Drafts, FilesFor, Hub, KeptDraft, ReadBack, Round};
use gpui_kit::{App, Context, Window};
use protocol::attachment::Attachment;
use protocol::model::{AttachmentId, NewWorkspaceDraft, NewWorkspaceDraftToKeep};
use protocol::prompt::says_or_carries;

use super::{NewWorkspacePane, StartEvent};
use crate::attached::read_back;

pub(crate) struct Keeping {
    hub: Hub,
    keeper: Drafts,
    /// The hub's connection when last read back, so what couldn't be read back is read again once the next
    /// connection has caught up.
    round: Round,
    kept: NewWorkspaceDraft,
    /// Attachments being restored, in the record's order, which come before any here.
    restoring: Vec<Attachment>,
}

impl Keeping {
    pub(crate) fn new(hub: Hub) -> Self {
        let (keeper, round) = (hub.drafts(), hub.round());
        Self { hub, keeper, round, kept: NewWorkspaceDraft::default(), restoring: Vec::new() }
    }

    pub(super) fn hub(&self) -> &Hub {
        &self.hub
    }
}

impl NewWorkspacePane {
    /// Keeps the draft once typing pauses, or at once for a change nobody's still typing. Each file the hub hasn't
    /// been given goes first.
    pub(super) fn keep(&mut self, at_once: bool, cx: &App) {
        if self.opening.is_some() {
            return;
        }
        let keeper = self.keeping.keeper.clone();
        self.attached.keep(&keeper, &FilesFor::NewWorkspace);
        let draft = DraftChange::NewWorkspace(self.to_keep(cx));
        if at_once {
            keeper.set(draft);
        } else {
            keeper.typed(draft);
        }
    }

    /// Has the hub let go of `files`. Call it after keeping the draft that no longer names them, since the hub keeps a
    /// file that's named.
    pub(super) fn let_go_of(&self, files: &[AttachmentId]) {
        let keeper = &self.keeping.keeper;
        for file in files {
            keeper.detach(FilesFor::NewWorkspace, file);
        }
    }

    /// Files still being read back come first, where they'll be put back, so the draft goes on naming them.
    pub(super) fn to_keep(&self, cx: &App) -> NewWorkspaceDraftToKeep {
        let coming_back = self.keeping.restoring.iter().map(|file| file.id.clone());
        NewWorkspaceDraftToKeep {
            agent: self.chosen_agent,
            level_id: self.level_id,
            speed: self.speed.clone(),
            repository_id: self.selected_repository(),
            project_id: Some(self.project.clone()),
            text: self.prompt.text(cx),
            files: coming_back.chain(self.attached.ids()).collect(),
            model: self.model.clone(),
            effort: self.effort.clone(),
            mode: self.mode,
            provider: self.provider.clone(),
        }
    }

    /// What the record doesn't say, such as a project it names that isn't offered, can't differ.
    fn has_kept(&self, kept: &NewWorkspaceDraft, cx: &App) -> bool {
        let here = self.to_keep(cx);
        let (files, there): (HashSet<_>, HashSet<_>) =
            (here.files.into_iter().collect(), kept.files.iter().map(|file| file.id.clone()).collect());
        let project = kept.project_id.as_ref().filter(|project| self.offers(project));
        here.agent == kept.agent
            && here.level_id == kept.level_id
            && here.speed == kept.speed
            && kept.repository_id.as_ref().is_none_or(|id| here.repository_id.as_ref() == Some(id))
            && here.text == kept.text
            && files == there
            && project.is_none_or(|project| *project == self.project)
            && here.model == kept.model
            && here.effort == kept.effort
            && here.mode == kept.mode
            && here.provider == kept.provider
    }

    fn offers(&self, project: &protocol::model::ProjectId) -> bool {
        self.offer.projects.iter().any(|(id, _)| id == project)
    }

    /// None is shown while something from here is on its way to the hub, so what's typed here is never undone as it's
    /// typed. Whatever comes in its place is the hub's already, so none of it is kept again.
    pub(crate) fn take_kept(&mut self, kept: NewWorkspaceDraft, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.is_some() {
            return;
        }
        let keeper = &self.keeping.keeper;
        let elsewhere = keeper.from_elsewhere(&KeptDraft::new_workspace(&kept));
        if elsewhere {
            keeper.took(KeptDraft::new_workspace(&kept));
        }
        let taken = elsewhere && !self.has_kept(&kept, cx);
        self.keeping.kept = kept;
        if !taken {
            return;
        }
        let kept = self.keeping.kept.clone();
        if let Some(project) = kept.project_id.filter(|project| self.offers(project)) {
            self.project = project;
            self.repository = kept.repository_id;
            self.provider = kept.provider;
        }
        self.chosen_agent = kept.agent;
        self.model = kept.model;
        self.effort = kept.effort;
        self.speed = kept.speed;
        self.level_id = kept.level_id;
        self.plan(kept.mode.is_some_and(|mode| mode.plan));
        // A file it stopped naming is let go of by whoever took it out.
        let named: HashSet<AttachmentId> = kept.files.iter().map(|file| file.id.clone()).collect();
        self.attached.retain(|file| named.contains(file));
        let here: HashSet<AttachmentId> = self.attached.ids().collect();
        self.keeping.restoring = kept.files.into_iter().filter(|file| !here.contains(&file.id)).collect();
        if *self.prompt.input.read(cx).text() != kept.text {
            self.prompt.restore_at_end(kept.text, window, cx);
        }
        self.bring_back(cx);
        cx.notify();
    }

    pub(super) fn bring_back_on_a_new_round(&mut self, cx: &mut Context<Self>) {
        let round = self.keeping.hub.round();
        if std::mem::replace(&mut self.keeping.round, round) != round {
            self.bring_back(cx);
        }
    }

    fn bring_back(&self, cx: &mut Context<Self>) {
        let files = self.keeping.restoring.clone();
        if files.is_empty() {
            return;
        }
        read_back(self.keeping.hub.clone(), FilesFor::NewWorkspace, files, Self::brought_back, cx);
    }

    /// Has the hub keep what's here only if that isn't what its record says, since keeping it otherwise could undo a
    /// change made elsewhere that hasn't arrived yet.
    fn brought_back(&mut self, read: ReadBack, cx: &mut Context<Self>) {
        let Some(CameBack { files, unread }) = read.came_back(&self.keeping.restoring) else { return };
        self.keeping.restoring.clear();
        let mut problems: Vec<String> = unread.iter().map(ToString::to_string).collect();
        problems.extend(self.attached.bring_back(files, &FilesFor::NewWorkspace));
        for problem in problems {
            cx.emit(StartEvent::Error(problem));
        }
        if !self.has_kept(&self.keeping.kept, cx) {
            self.keep(true, cx);
        }
        cx.notify();
    }

    /// A read already on its way is dropped once it's back, as no longer waited for.
    pub(super) fn stop_bringing_back(&mut self) -> Vec<Attachment> {
        std::mem::take(&mut self.keeping.restoring)
    }

    /// Reads `files` back too, before any still being read back, leaving out any that's here already.
    pub(super) fn bring_back_too(&mut self, files: Vec<Attachment>, cx: &mut Context<Self>) {
        let here: HashSet<AttachmentId> = self.attached.ids().chain(self.restoring_ids()).collect();
        let mut files: Vec<Attachment> = files.into_iter().filter(|file| !here.contains(&file.id)).collect();
        if files.is_empty() {
            return;
        }
        files.append(&mut self.keeping.restoring);
        self.keeping.restoring = files;
        self.bring_back(cx);
    }

    pub(super) fn restoring_ids(&self) -> impl Iterator<Item = AttachmentId> + '_ {
        self.keeping.restoring.iter().map(|file| file.id.clone())
    }

    pub(crate) fn would_lose(&self, cx: &App) -> bool {
        let unkept = self.keeping.keeper.unkept(&DraftKey::NewWorkspace);
        self.after_retry.is_some()
            || (unkept || self.opening.is_some()) && says_or_carries(&self.prompt.text(cx), self.attached.len())
    }
}

#[cfg(any(test, feature = "testing"))]
impl NewWorkspacePane {
    pub fn kept(&self) -> &NewWorkspaceDraft {
        &self.keeping.kept
    }

    /// Takes a kept draft at once, for a test to act before what that starts has run.
    pub fn take_kept_now(&mut self, kept: NewWorkspaceDraft, window: &mut Window, cx: &mut Context<Self>) {
        self.take_kept(kept, window, cx);
    }
}
