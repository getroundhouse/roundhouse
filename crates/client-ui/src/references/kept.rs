use std::sync::Arc;

use client_core::records::{Snapshot, Tie};
use client_core::{ChipKey, ChipView, RecordsFeed};
use gpui_kit::{App, ElementId, Window};
use parking_lot::Mutex;
use protocol::link::Link;
use protocol::model::{ChatId, Observed, PullRequestNumber, ReferenceAsk, ReferenceSaid, WorkspaceId};

use super::book::Book;
use super::roundhouse::Resolved;
use crate::Destination;

/// What draws something, such as a transcript's row, which is told when what it drew changes.
pub trait Waiter: Copy + PartialEq + Send + Sync + 'static {}

impl<W: Copy + PartialEq + Send + Sync + 'static> Waiter for W {}

/// What a view knows of those it draws. `W` is what draws one, such as a transcript's row, which is told when what's
/// known of it changes. Cheap to clone.
#[derive(Clone)]
pub struct References<W> {
    pub links: Links<W>,
    workspace: Arc<WorkspaceId>,
    go_to: Arc<GoTo>,
}

/// Links can be shown before a workspace exists. Only repository lookups and navigation need the surrounding view.
pub struct Links<W>(Arc<Shared<W>>);

impl<W> Clone for Links<W> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

struct Shared<W> {
    known: Mutex<Books<W>>,
    records: Mutex<Option<RecordsFeed>>,
    chips: Mutex<Option<ChipView>>,
    heard_from: Mutex<Option<Snapshot>>,
    changed: Changed<W>,
    /// Whether what draws a reference is in sight, since one can be drawn out of sight, as a row is when it's drawn
    /// only to be measured.
    in_sight: InSight<W>,
}

struct Books<W> {
    github: Book<W, ReferenceAsk, ReferenceSaid>,
    local: Book<W, Link, Resolved>,
    settling: bool,
}

type Changed<W> = Box<dyn Fn(Vec<W>, &mut App) + Send + Sync>;
type InSight<W> = Box<dyn Fn(&W, &App) -> bool + Send + Sync>;
type GoTo = dyn Fn(Destination, &mut App) + Send + Sync;

impl<W: Waiter> References<W> {
    /// `changed` redraws what drew those whose word from the hub changed, and `go_to` shows a workspace, as a card's
    /// menu asks.
    pub fn new(
        workspace: WorkspaceId,
        changed: impl Fn(Vec<W>, &mut App) + Send + Sync + 'static,
        go_to: impl Fn(Destination, &mut App) + Send + Sync + 'static,
        in_sight: impl Fn(&W, &App) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self { links: Links::new(changed, in_sight), workspace: Arc::new(workspace), go_to: Arc::new(go_to) }
    }

    pub fn read(&self, ask: &ReferenceAsk, drawer: W, cx: &mut App) -> Option<ReferenceSaid> {
        self.links.read(ask, drawer, cx)
    }

    pub fn inline(&self, link: &Link, words: &str, id: ElementId, drawer: W, cx: &mut App) -> Option<look::Chip> {
        self.links.local(link, drawer, cx).map(|chip| chip.draw(link, words, Some(id)))
    }

    pub fn open(&self, link: &Link, cx: &mut App) {
        if let Some(records) = self.links.snapshot()
            && let Some(target) = Resolved::read(&records, link).and_then(Resolved::destination)
        {
            (self.go_to)(target, cx);
        }
    }

    /// What a right-click on `link`'s chip offers, which is nothing while it leads nowhere.
    pub fn link_rows(&self, menu: look::Menu, link: &Link, window: &Window) -> look::Menu {
        let resolved = self.links.snapshot().and_then(|records| Resolved::read(&records, link));
        if resolved.and_then(Resolved::destination).is_none() {
            return menu;
        }
        let (references, opened) = (self.clone(), link.clone());
        crate::roundhouse_link_rows(menu, link, move |cx| references.open(&opened, cx), window)
    }

    /// `#1021` in the repository the chat's workspace is on, and `owner/name#41` in another.
    pub fn label(&self, ask: &ReferenceAsk) -> String {
        self.links.snapshot().unwrap_or_default().reference_label(&self.workspace, ask)
    }

    /// What's numbered `number` in the repository the chat's workspace is on, as a follow names its pull requests.
    /// `None` until the workspace's project is known to be linked to one on GitHub.
    pub(super) fn in_this_repository(&self, number: PullRequestNumber) -> Option<ReferenceAsk> {
        self.links.snapshot()?.in_workspace_repository(&self.workspace, number)
    }

    pub(super) fn tie(&self, reference: &ReferenceSaid) -> Tie {
        self.links.snapshot().map_or(Tie::None, |snapshot| snapshot.reference_tie(&self.workspace, reference))
    }

    pub(super) fn go_to(&self, id: WorkspaceId, cx: &mut App) {
        (self.go_to)(Destination::Workspace(id), cx);
    }
}

impl<W: Waiter> Links<W> {
    pub fn new(
        changed: impl Fn(Vec<W>, &mut App) + Send + Sync + 'static,
        in_sight: impl Fn(&W, &App) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Shared {
            known: Mutex::new(Books { github: Book::new(), local: Book::new(), settling: false }),
            records: Mutex::new(None),
            chips: Mutex::new(None),
            heard_from: Mutex::new(None),
            changed: Box::new(changed),
            in_sight: Box::new(in_sight),
        }))
    }

    pub fn follow_records(&self, records: RecordsFeed) {
        *self.0.records.lock() = Some(records);
    }

    /// `None` until the hub has said. What's drawn in a frame is what's shown once it's drawn.
    fn read(&self, ask: &ReferenceAsk, drawer: W, cx: &mut App) -> Option<ReferenceSaid> {
        let said = self.snapshot().and_then(|records| said(&records, ask));
        let said = self.0.known.lock().github.drawn(ask, drawer, said);
        self.drawing(cx);
        said
    }

    pub(super) fn local(&self, link: &Link, drawer: W, cx: &mut App) -> Option<Resolved> {
        let resolved = self.snapshot().and_then(|records| Resolved::read(&records, link));
        let chip = self.0.known.lock().local.drawn(link, drawer, resolved);
        self.drawing(cx);
        chip
    }

    /// Tells what drew each that changed once the update this is called in is done, since what drew it may be in it.
    pub fn records_changed(&self, records: &Snapshot, cx: &mut App) {
        let mut heard = records.clone();
        heard.release_directory();
        let earlier = self.0.heard_from.lock().replace(heard);
        let since = earlier.as_ref().map(|earlier| records.changes_since(earlier));
        let changed = |ask: &ReferenceAsk| since.as_ref().is_none_or(|since| since.reference_said(ask));
        let mut known = self.0.known.lock();
        let mut drawers = known.github.heard(|ask| changed(ask).then(|| said(records, ask)).flatten());
        for drawer in known.local.heard(|link| Resolved::read(records, link)) {
            if !drawers.contains(&drawer) {
                drawers.push(drawer);
            }
        }
        let targets = known
            .local
            .shown
            .iter()
            .any(|link| matches!(link, Link::Proposal(_)))
            .then(|| chats(&known.local.shown, records));
        drop(known);
        if let Some(targets) = targets
            && let Some(view) = &*self.0.chips.lock()
        {
            view.show_chats(targets);
        }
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
            let again = shown && known.github.hidden;
            known.github.hidden = !shown;
            known.local.hidden = !shown;
            let hides = !shown && (!known.github.shown.is_empty() || !known.local.shown.is_empty());
            if hides {
                known.github.shown.clear();
                known.local.shown.clear();
            }
            (again, hides)
        };
        // Apart from the book's lock, as hearing from the hub takes them the other way round.
        if hides {
            self.0.chips.lock().take();
        }
        again
    }

    fn settle_after(&self, cx: &mut App) {
        let references = self.clone();
        cx.defer(move |cx| {
            let in_sight = |by: &W| (references.0.in_sight)(by, cx);
            let mut known = references.0.known.lock();
            known.settling = false;
            let github = known.github.settled(in_sight);
            let local = known.local.settled(in_sight);
            if github.is_none() && local.is_none() {
                return;
            }
            let mut shown: Vec<_> = known.github.shown.iter().cloned().map(ChipKey::Github).collect();
            let links = known.local.shown.clone();
            drop(known);
            shown.extend(links.iter().filter_map(|link| {
                if let Link::Proposal(id) = link { Some(ChipKey::Proposal(id.clone())) } else { None }
            }));
            let mut chips = references.0.chips.lock();
            if shown.is_empty() && !links.iter().any(|link| matches!(link, Link::Chat(_))) {
                chips.take();
                return;
            }
            let records = references.0.records.lock();
            let Some(feed) = records.as_ref() else { return };
            let view = chips.get_or_insert_with(|| feed.chips().view());
            view.show(shown);
            view.show_chats(chats(&links, &feed.snapshot()));
        });
    }

    fn snapshot(&self) -> Option<Snapshot> {
        self.0.records.lock().as_ref().map(RecordsFeed::snapshot)
    }
}

fn chats(links: &[Link], records: &Snapshot) -> Vec<ChatId> {
    links
        .iter()
        .filter_map(|link| match link {
            Link::Chat(id) => Some(id.clone()),
            Link::Proposal(id) => Some(records.proposal_listing(id)?.summary.as_ref()?.chat_id.clone()),
            Link::Workspace(_) | Link::Project(_) => None,
        })
        .collect()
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
