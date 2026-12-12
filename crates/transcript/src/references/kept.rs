use std::sync::Arc;

use client_core::records::Snapshot;
use client_core::{GithubView, RecordsFeed};
use gpui_kit::{App, WeakEntity};
use parking_lot::Mutex;
use protocol::model::{
    GithubRepositoryName, IssueNumber, Observed, PullRequestNumber, ReferenceAsk, ReferenceSaid, WorkspaceId,
};

use super::book::Book;
use crate::linked_images::Waiter;
use crate::texts::Of;
use crate::transcript::{Transcript, TranscriptEvent};

/// `W` is what draws one, such as a transcript's row, which is told when what's known of it changes. Cheap to clone.
pub(crate) struct References<W>(Arc<Shared<W>>);

impl<W> Clone for References<W> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

struct Shared<W> {
    /// Whose repository a chip names a reference in by only its number.
    workspace: WorkspaceId,
    known: Mutex<Book<W>>,
    records: Mutex<Option<RecordsFeed>>,
    github: Mutex<Option<GithubView>>,
    heard_from: Mutex<Option<Snapshot>>,
    changed: Changed<W>,
    /// Whether what draws a reference is in sight, since one can be drawn out of sight, as a row is when it's drawn
    /// only to be measured.
    in_sight: InSight<W>,
    go_to: GoTo,
}

type Changed<W> = Box<dyn Fn(Vec<W>, &mut App) + Send + Sync>;
type InSight<W> = Box<dyn Fn(&W, &App) -> bool + Send + Sync>;
type GoTo = Box<dyn Fn(WorkspaceId, &mut App) + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Tie {
    /// In none of the hub's workspaces, or an issue.
    None,
    /// The pull request of the chat's workspace.
    ThisOne { branch: String },
    /// Another workspace's pull request.
    Elsewhere { id: WorkspaceId, name: String, branch: String, archived: bool },
}

impl References<Of> {
    /// Each of whose rows is measured again when what's known of one it draws changes.
    pub(crate) fn of_transcript(workspace: WorkspaceId, transcript: WeakEntity<Transcript>) -> Self {
        let (changed, go_to, in_sight) = (transcript.clone(), transcript.clone(), transcript);
        Self::new(
            workspace,
            move |drawers, cx| {
                let _ = changed.update(cx, |transcript, cx| {
                    for of in drawers {
                        match of {
                            Of::Event(seq) => transcript.remeasure(seq, cx),
                            Of::Head | Of::Tail | Of::Foot | Of::Document(_) => transcript.redrawn(of, cx),
                        }
                    }
                    cx.notify();
                });
            },
            move |workspace, cx| {
                let _ = go_to.update(cx, |_, cx| cx.emit(TranscriptEvent::GoToWorkspace { workspace }));
            },
            move |of, cx| in_sight.upgrade().is_some_and(|transcript| transcript.read(cx).in_sight(*of)),
        )
    }
}

impl<W: Waiter> References<W> {
    pub(crate) fn new(
        workspace: WorkspaceId,
        changed: impl Fn(Vec<W>, &mut App) + Send + Sync + 'static,
        go_to: impl Fn(WorkspaceId, &mut App) + Send + Sync + 'static,
        in_sight: impl Fn(&W, &App) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Shared {
            workspace,
            known: Mutex::new(Book::new()),
            records: Mutex::new(None),
            github: Mutex::new(None),
            heard_from: Mutex::new(None),
            changed: Box::new(changed),
            go_to: Box::new(go_to),
            in_sight: Box::new(in_sight),
        }))
    }

    pub(crate) fn follow_records(&self, records: RecordsFeed) {
        *self.0.records.lock() = Some(records);
    }

    /// `None` until the hub has said. What's drawn in a frame is what's shown once it's drawn.
    pub(crate) fn read(&self, ask: &ReferenceAsk, drawer: W, cx: &mut App) -> Option<ReferenceSaid> {
        let records = self.0.records.lock().as_ref().map(RecordsFeed::snapshot);
        let said = records.and_then(|records| said(&records, ask));
        let (said, first) = self.0.known.lock().drawn(ask, drawer, said);
        if first {
            self.settle_after(cx);
        }
        said
    }

    /// Tells what drew each that changed once the update this is called in is done, since what drew it may be in it.
    pub(crate) fn records_changed(&self, records: &Snapshot, cx: &mut App) {
        let earlier = self.0.heard_from.lock().replace(records.clone());
        let since = earlier.as_ref().map(|earlier| records.changes_since(earlier));
        let changed = |ask: &ReferenceAsk| since.as_ref().is_none_or(|since| since.reference_said(ask));
        let drawers = self.0.known.lock().heard(|ask| changed(ask).then(|| said(records, ask)).flatten());
        if drawers.is_empty() {
            return;
        }
        let shared = self.0.clone();
        cx.defer(move |cx| (shared.changed)(drawers, cx));
    }

    /// Settles what's shown after the drawing, so what's shown once it's drawn is what it draws, even when that's none.
    pub(crate) fn drawing(&self, cx: &mut App) {
        let first = !std::mem::replace(&mut self.0.known.lock().settling, true);
        if first {
            self.settle_after(cx);
        }
    }

    /// Sets whether the chat is shown, so it shows none while it's not. Returns whether it's shown again after it
    /// wasn't.
    pub(crate) fn set_shown(&self, shown: bool) -> bool {
        let (again, hides) = {
            let mut known = self.0.known.lock();
            let again = shown && known.hidden;
            known.hidden = !shown;
            let hides = !shown && !known.shown.is_empty();
            if hides {
                known.shown.clear();
            }
            (again, hides)
        };
        // Apart from the book's lock, as hearing from the hub takes them the other way round.
        if hides && let Some(view) = &*self.0.github.lock() {
            view.show(Vec::new());
        }
        again
    }

    fn settle_after(&self, cx: &mut App) {
        let references = self.clone();
        cx.defer(move |cx| {
            let in_sight = |by: &W| (references.0.in_sight)(by, cx);
            let Some(shown) = references.0.known.lock().settled(in_sight) else { return };
            let mut github = references.0.github.lock();
            if github.is_none() {
                *github = references.0.records.lock().as_ref().map(|records| records.github().view());
            }
            if let Some(view) = &*github {
                view.show(shown);
            }
        });
    }

    /// `#1021` in the repository the chat's workspace is on, as GitHub last called the one its project is linked to,
    /// and `owner/name#41` in another.
    pub(crate) fn label(&self, ask: &ReferenceAsk) -> String {
        let (repository, number) = (ask.repository.as_str(), ask.number);
        if self.own_repository().is_some_and(|own| own.as_str().eq_ignore_ascii_case(repository)) {
            format!("#{number}")
        } else {
            format!("{repository}#{number}")
        }
    }

    /// What's numbered `number` in the repository the chat's workspace is on, as a follow names its pull requests.
    /// `None` until the workspace's project is known to be linked to one on GitHub.
    pub(crate) fn in_this_repository(&self, number: PullRequestNumber) -> Option<ReferenceAsk> {
        let number = IssueNumber::try_from(number.get()).ok()?;
        Some(ReferenceAsk { repository: self.own_repository()?, number })
    }

    fn own_repository(&self) -> Option<GithubRepositoryName> {
        self.0.records.lock().as_ref().and_then(|records| {
            let snapshot = records.snapshot();
            let workspace = snapshot.workspaces().iter().find(|workspace| workspace.id == self.0.workspace)?;
            let repo = snapshot.repos().iter().find(|repo| repo.id == workspace.repo_id)?;
            snapshot.github_name(repo).cloned()
        })
    }

    pub(crate) fn tie(&self, reference: &ReferenceSaid) -> Tie {
        let Some(records) = self.0.records.lock().clone() else { return Tie::None };
        let Some(about) = reference.about() else { return Tie::None };
        let snapshot = records.snapshot();
        // This workspace, then one that isn't archived, then the newest archived, since a pull request can be in
        // several.
        let Some(workspace) = (snapshot.workspaces().iter())
            .filter(|workspace| workspace.pull_request_linked().is_some_and(|link| link.url == about.url))
            .max_by_key(|workspace| {
                (workspace.id == self.0.workspace, workspace.archived_at_ms.is_none(), workspace.archived_at_ms)
            })
        else {
            return Tie::None;
        };
        let branch = workspace.branch.to_string();
        if workspace.id == self.0.workspace {
            return Tie::ThisOne { branch };
        }
        let name = workspace.title.as_ref().map_or_else(|| workspace.name.clone(), ToString::to_string);
        Tie::Elsewhere { id: workspace.id.clone(), name, branch, archived: workspace.archived_at_ms.is_some() }
    }

    pub(crate) fn go_to(&self, id: WorkspaceId, cx: &mut App) {
        (self.0.go_to)(id, cx);
    }
}

/// One of a kind this build doesn't know is `None` too, as [`ReferenceSaid::Unknown`] says, and what's drawn keeps what
/// was known before.
fn said(records: &Snapshot, ask: &ReferenceAsk) -> Option<ReferenceSaid> {
    match records.reference_said(ask) {
        Observed::Current { value: ReferenceSaid::Unknown }
        | Observed::AsOf { value: ReferenceSaid::Unknown, .. }
        | Observed::NotKnown
        | Observed::Unknown => None,
        Observed::Current { value } | Observed::AsOf { value, .. } => Some(value.clone()),
    }
}
