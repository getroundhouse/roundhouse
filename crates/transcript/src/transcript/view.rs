use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use client_core::hints::Around;
use client_core::session_log::{RecordedApprovals, SessionLog};
use client_core::{Hub, OpenSession, RecordsFeed, Round, View};
use client_ui::references::References;
use events::TranscriptEvent;
use find::Finding;
use gpui_kit::{
    App, AppContext, Context, Entity, EventEmitter, IntoElement, ParentElement as _, StyleRefinement, Styled as _,
    Task, div,
};
use look::MovingMarks;
use protocol::attachment::Attachment;
use protocol::event::SessionEvent;
use protocol::model::{Seq, Session, SessionId, SubagentId};
use record::{AtWork, tick};

use super::drawing::row_of;
use super::{Model, events, find, outline, record};
use crate::DictationHints;
use crate::attachments::Loaded;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::linked_images::{LinkedImages, ReadFrom};
use crate::list::TranscriptList;
use crate::questions::QuestionPanel;
use crate::selection::{Asked, Selection};
use crate::texts::{Of, Texts};

pub struct Transcript {
    pub(super) hub: Hub,
    /// The hub's round as of the last catch up, since it asks again for what failed on the one before once on each new
    /// one.
    pub(super) round: Round,
    pub(super) read_only: bool,
    pub(super) session_id: SessionId,
    /// The list's id, which differs between a chat and the subagent tab showing its work.
    pub(super) list_id: String,
    pub(super) session: OpenSession,
    /// Every row of a frame is drawn from it, and everything else reads it, until the next catch up.
    pub(super) log: Arc<SessionLog>,
    pub(super) model: Rc<RefCell<Model>>,
    pub(super) linked: LinkedImages<Of>,
    pub(super) references: References<Of>,
    pub(super) texts: Texts,
    pub(super) selection: Selection,
    pub(super) list: TranscriptList,
    pub(super) goal: Option<super::GoalInChat>,
    pub(super) _changes: Task<()>,
    pub(super) ticking: Option<Task<()>>,
    pub(super) outline: outline::Outline,
    pub(super) asking: Option<Entity<QuestionPanel>>,
    /// The transcript draws a question once it's answered.
    pub(super) waiting: Vec<Seq>,
    pub(super) finding: Option<Finding>,
    pub(super) dictation_hints: Option<DictationHints>,
    /// The moving marks the rows leave room for, which [`Transcript::drawn`] paints, so their frames don't draw the
    /// transcript again.
    pub(super) moving: MovingMarks,
}

impl EventEmitter<TranscriptEvent> for Transcript {}

impl Transcript {
    /// Each subagent's call is drawn from its record, which `records` keeps, as it does the chat's other records while
    /// this shows it.
    pub fn new(hub: Hub, records: &RecordsFeed, session: &Session, cx: &mut Context<Self>) -> Self {
        let at_work = AtWork::of(&records.snapshot(), session);
        Self::start(hub, records, session, View::Own, at_work, cx)
    }

    #[must_use]
    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self.model.borrow_mut().retry_at = None;
        self
    }

    #[must_use]
    pub fn with_file_links(mut self, files: crate::FileLinks) -> Self {
        self.selection.file_links = Some(files);
        self
    }

    /// Its record says whether it's at work. The chat says what it has in the background.
    pub fn subagent(
        hub: Hub,
        records: &RecordsFeed,
        session: &Session,
        subagent: SubagentId,
        cx: &mut Context<Self>,
    ) -> Self {
        let view = View::Subagent(subagent.clone());
        let transcript = Self::start(hub, records, session, view, AtWork::default(), cx);
        transcript.model.borrow_mut().alone = Some(subagent);
        transcript
    }

    pub(super) fn start(
        hub: Hub,
        records: &RecordsFeed,
        session: &Session,
        view: View,
        at_work: AtWork,
        cx: &mut Context<Self>,
    ) -> Self {
        let list_id = match &view {
            View::Subagent(call) => format!("{}-{call}", session.id),
            View::Own => session.id.to_string(),
        };
        let open = hub.open_session(session, view);
        let log = open.version();
        let this = cx.weak_entity();
        let texts = Texts::new(move |of, cx| {
            let _ = this.update(cx, |transcript, cx| transcript.redrawn(of, cx));
        });
        let references = crate::references::of_transcript(session.workspace_id.clone(), cx.weak_entity());
        references.links.follow_records(records.clone());
        let selection = Selection::new(texts.clone(), cx.focus_handle()).with_links(&references);
        let list = TranscriptList::new(selection.clone(), cx);
        let (rows, loaded) = rows_and_loaded(&log);
        list.set_rows(rows, loaded);
        let linked = LinkedImages::new(
            hub.clone(),
            ReadFrom::Chat(session.id.clone()),
            Self::remeasure_waiting(cx.weak_entity()),
        );
        let ticking = tick(&at_work, cx);
        let model = Rc::new(RefCell::new(Model {
            approvals: RecordedApprovals::of(session),
            groups: crate::rows::repeated::Groups::read(&log, |_| false),
            claims: session.agent_capabilities.clone(),
            tool_servers: records.snapshot().tool_server_names(&session.id),
            records: records.snapshot(),
            ..Model::with(at_work)
        }));
        let following = Self::listen(&open, cx);
        Self {
            round: hub.round(),
            hub,
            read_only: false,
            session_id: session.id.clone(),
            list_id,
            session: open,
            log,
            model,
            linked,
            references,
            texts,
            selection,
            list,
            goal: None,
            _changes: following,
            ticking,
            outline: outline::Outline::default(),
            asking: None,
            waiting: Vec::new(),
            finding: None,
            dictation_hints: None,
            moving: MovingMarks::default(),
        }
    }

    fn listen(open: &OpenSession, cx: &mut Context<Self>) -> Task<()> {
        let signals = open.changed().clone();
        cx.spawn(async move |this, cx| {
            while signals.recv_async().await.is_ok() {
                if this.update(cx, Transcript::catch_up).is_err() {
                    return;
                }
            }
        })
    }

    /// Cached, so it's drawn again only when it changes, with the marks that move at the end of the chat painted over
    /// it.
    pub fn drawn(this: &Entity<Self>, cx: &App) -> impl IntoElement {
        let over = this.read(cx).moving.over();
        let cached = this.clone().cached(StyleRefinement::default().size_full());
        div().relative().size_full().child(cached).child(over)
    }

    pub fn log(&self) -> &SessionLog {
        &self.log
    }

    pub fn set_dictation_hints(&mut self, hints: impl for<'a> Fn(&'a App) -> Around<'a> + 'static) {
        self.dictation_hints = Some(Box::new(hints));
    }

    pub(crate) fn dictation_around<'a>(&'a self, cx: &'a App) -> Around<'a> {
        let around = self.dictation_hints.as_ref().map_or_else(Around::default, |hints| hints(cx));
        Around { chat: Some(&self.log), ..around }
    }

    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    pub fn list(&self) -> &TranscriptList {
        &self.list
    }

    /// Asks again for what failed on the one before, in case the connection was why. It's called whenever the session
    /// or the records change.
    pub(super) fn caught_up_again(&mut self, cx: &mut Context<Self>) {
        let round = self.hub.round();
        if std::mem::replace(&mut self.round, round) == round {
            return;
        }
        self.find_on_new_connection();
        self.model.borrow_mut().fresh_unavailable = false;
        self.model.borrow_mut().pictures.retain(|_, picture| !matches!(picture, Loaded::Unreadable));
        self.linked.caught_up_again(cx);
        // A row asks for its pictures as it's drawn, and the list keeps each row it has drawn until it's out of date.
        self.list.all_out_of_date();
        cx.notify();
    }

    /// Newest last.
    pub fn open_approvals(&self) -> Vec<SessionEvent> {
        let m = self.model.borrow();
        self.log.open_approvals(&m.approvals).into_iter().cloned().collect()
    }

    pub fn loaded_events(&self) -> usize {
        self.log.loaded_events()
    }

    /// Not counting the streaming tail.
    pub fn row_count(&self) -> usize {
        self.log.row_count()
    }

    /// Copies what's selected, or lets the action go on when nothing is.
    pub fn copy_selection(&self, cx: &mut App) {
        self.selection.copy(cx);
    }

    /// Scrolls up a page, for the same key from the composer.
    pub fn page_up(&self, cx: &mut Context<Self>) {
        self.selection.paging().ask(Asked::Screens(-1.0));
        cx.notify();
    }

    /// Scrolls down a page, for the same key from the composer.
    pub fn page_down(&self, cx: &mut Context<Self>) {
        self.selection.paging().ask(Asked::Screens(1.0));
        cx.notify();
    }

    /// Takes the session's newest log and tells the list what changed, so every frame until the next is drawn from a
    /// log whose changes the list has been told of.
    pub(super) fn catch_up(&mut self, cx: &mut Context<Self>) {
        self.caught_up_again(cx);
        let (log, changes) = self.session.catch_up();
        self.model.borrow_mut().update_rows(&self.log, &log, &changes, &self.list);
        self.log = log;
        let errors = self.session.take_errors();
        // What's asked opens and closes with an event, its own row rather than the tail, or is fetched separately.
        let events = self.log.row_count();
        let events_changed = changes.rows.as_ref().is_some_and(|changed| changed.start < events);
        let (rows, loaded) = rows_and_loaded(&self.log);
        self.list.set_rows(rows, loaded);
        self.list.follow_prompt(|seq| self.log.outline_row(seq));
        self.follow_retry();
        self.texts.let_go(&self.log, self.selection.held().as_ref());
        self.model.borrow_mut().outputs.let_go(&self.log);
        if let Some(changed) = changes.rows {
            // The agent's own failure, unlike a subagent's, changes how rows around it are drawn.
            let redrawn = crate::rows::redrawn_with(&self.log, changed);
            self.list.out_of_date(redrawn.clone());
            self.find_in_changes(redrawn, cx);
        }
        if events_changed {
            self.locate_goal(cx);
        }
        if events_changed || changes.requests_fetched {
            self.follow_question(cx);
        }
        // What the search has read since, and a match whose row was loading, which may be here now.
        self.find_news(cx);
        self.go_on(cx);
        for error in errors {
            cx.emit(TranscriptEvent::Error(error.to_string()));
        }
        if changes.turns_ended > 0 {
            cx.emit(TranscriptEvent::TurnEnded);
        }
        cx.notify();
    }

    /// The row stays where it is in the window, with the fold where it was clicked, as far as the chat's end lets it.
    pub(crate) fn set_open(&mut self, seq: Seq, key: ItemKey, fold: Fold, open: bool, cx: &mut Context<Self>) {
        self.model.borrow_mut().choose_fold(key, fold, open, &self.list);
        if let Some(row) = self.log.row_of(seq) {
            self.list.keep_still(row, open);
            self.list.out_of_date(row..row + 1);
        }
        self.remeasure(seq, cx);
    }

    /// The row stays where it is in the window, as far as the chat's end lets it.
    pub(crate) fn set_open_at_end(&mut self, key: ItemKey, fold: Fold, open: bool, cx: &mut Context<Self>) {
        self.model.borrow_mut().folds.choose(key, fold, open);
        self.list.keep_still(self.list.row_count().saturating_sub(1), open);
        self.redraw_end();
        cx.notify();
    }

    pub(crate) fn remeasure(&mut self, seq: Seq, cx: &mut Context<Self>) {
        // Not loaded, so not measured either.
        if let Some(row) = self.log.row_drawing(seq) {
            self.list.out_of_date(row..row + 1);
            // What it draws has changed too.
            self.find_in_changes(row..row + 1, cx);
        }
        cx.notify();
    }

    pub(crate) fn redrawn(&mut self, of: Of, cx: &mut Context<Self>) {
        if let Some(row) = row_of(&self.log, self.list.row_count(), of) {
            self.remeasure_row(row, cx);
        }
    }

    pub(crate) fn remeasure_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.list.out_of_date(row..row + 1);
        cx.notify();
    }

    /// A block someone opened or closed stays as they left it.
    pub fn set_thinking_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if !self.model.borrow_mut().folds.set_thinking_open(open) {
            return;
        }
        // Any row can hold thinking, so every row can change height.
        self.list.all_out_of_date();
        cx.notify();
    }

    /// Swaps in a smaller copy to draw of a picture that's here already and too big to draw as one picture, once it's
    /// decoded, which takes a while. Until then it draws nothing.
    pub(crate) fn shrink_to_draw(id: protocol::model::AttachmentId, picture: Loaded, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let picture = cx.background_spawn(async move { picture.shrunk_to_draw() }).await;
            let _ = this.update(cx, |t, cx| {
                t.model.borrow_mut().pictures.insert(id, picture);
                t.list.all_out_of_date();
                cx.notify();
            });
        })
        .detach();
    }

    /// Its shape can change the row's height: one a tool sent back is as tall as its shape makes it, and a prompt's can
    /// take the next one onto another line.
    pub(crate) fn load_picture(&mut self, seq: Option<Seq>, attachment: Attachment, cx: &mut Context<Self>) {
        let (hub, session) = (self.hub.clone(), self.session_id.clone());
        cx.spawn(async move |this, cx| {
            let id = attachment.id.clone();
            let (picture, round) = cx
                .background_spawn(async move {
                    let round = hub.round();
                    let read = hub.read_attachment(&session, &attachment.id).ok();
                    let picture = attachment.media_type.bitmap().zip(read);
                    (
                        picture
                            .map_or(Loaded::Unreadable, |(bitmap, bytes)| Loaded::read(bitmap, bytes).shrunk_to_draw()),
                        round,
                    )
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                // One that couldn't be read before a new connection caught up is asked for again as it's next drawn.
                if matches!(picture, Loaded::Unreadable) && t.hub.round() != round {
                    t.model.borrow_mut().pictures.remove(&id);
                } else {
                    t.model.borrow_mut().pictures.insert(id, picture);
                }
                match seq {
                    Some(seq) => t.remeasure(seq, cx),
                    None => cx.notify(),
                }
            });
        })
        .detach();
    }
}

/// The row after the log is the streaming tail, which is always there, and always loaded.
pub(super) fn rows_and_loaded(log: &SessionLog) -> (usize, Vec<std::ops::Range<usize>>) {
    let rows = log.row_count() + 1;
    let mut loaded = log.loaded_rows();
    loaded.push(rows - 1..rows);
    (rows, loaded)
}
