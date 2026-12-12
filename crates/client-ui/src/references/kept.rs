use std::sync::Arc;

use client_core::records::{Snapshot, Tie};
use client_core::{GithubView, RecordsFeed};
use gpui_kit::App;
use parking_lot::Mutex;
use protocol::model::{Observed, PullRequestNumber, ReferenceAsk, ReferenceSaid, WorkspaceId};

use super::book::Book;

/// What draws something, such as a transcript's row, which is told when what it drew changes.
pub trait Waiter: Copy + PartialEq + Send + Sync + 'static {}

impl<W: Copy + PartialEq + Send + Sync + 'static> Waiter for W {}

/// What a view knows of those it draws. `W` is what draws one, such as a transcript's row, which is told when what's
/// known of it changes. Cheap to clone.
pub struct References<W>(Arc<Shared<W>>);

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

impl<W: Waiter> References<W> {
    /// `changed` redraws what drew those whose word from the hub changed, and `go_to` shows a workspace, as a card's
    /// menu asks.
    pub fn new(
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

    pub fn follow_records(&self, records: RecordsFeed) {
        *self.0.records.lock() = Some(records);
    }

    /// `None` until the hub has said. What's drawn in a frame is what's shown once it's drawn.
    pub fn read(&self, ask: &ReferenceAsk, drawer: W, cx: &mut App) -> Option<ReferenceSaid> {
        let said = self.snapshot().and_then(|records| said(&records, ask));
        let (said, first) = self.0.known.lock().drawn(ask, drawer, said);
        if first {
            self.settle_after(cx);
        }
        said
    }

    /// Tells what drew each that changed once the update this is called in is done, since what drew it may be in it.
    pub fn records_changed(&self, records: &Snapshot, cx: &mut App) {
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
    pub fn drawing(&self, cx: &mut App) {
        let first = !std::mem::replace(&mut self.0.known.lock().settling, true);
        if first {
            self.settle_after(cx);
        }
    }

    /// Sets whether the chat is shown, so it shows none while it's not. Returns whether it's shown again after it
    /// wasn't.
    pub fn set_shown(&self, shown: bool) -> bool {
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

    /// `#1021` in the repository the chat's workspace is on, and `owner/name#41` in another.
    pub fn label(&self, ask: &ReferenceAsk) -> String {
        self.snapshot().unwrap_or_default().reference_label(&self.0.workspace, ask)
    }

    /// What's numbered `number` in the repository the chat's workspace is on, as a follow names its pull requests.
    /// `None` until the workspace's project is known to be linked to one on GitHub.
    pub(super) fn in_this_repository(&self, number: PullRequestNumber) -> Option<ReferenceAsk> {
        self.snapshot()?.in_workspace_repository(&self.0.workspace, number)
    }

    pub(super) fn tie(&self, reference: &ReferenceSaid) -> Tie {
        self.snapshot().map_or(Tie::None, |snapshot| snapshot.reference_tie(&self.0.workspace, reference))
    }

    pub(super) fn go_to(&self, id: WorkspaceId, cx: &mut App) {
        (self.0.go_to)(id, cx);
    }

    fn snapshot(&self) -> Option<Snapshot> {
        self.0.records.lock().as_ref().map(RecordsFeed::snapshot)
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
