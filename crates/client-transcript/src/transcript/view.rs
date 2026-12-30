use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use client_core::hints::Around;
use client_core::transcript_log::TranscriptLog;
use client_core::{Hub, RecordsFeed, Round, View};
use client_ui::references::References;
use events::TranscriptEvent;
use find::Finding;
use gpui_kit::{
    App, Context, Entity, EventEmitter, IntoElement, ParentElement as _, StyleRefinement, Styled as _, Task, div,
};
use look::MovingMarks;
use protocol::client::background::BackgroundWork;
use protocol::client::chat_controls::ChatControlState;
use protocol::client::chats::ChatMeta;
use protocol::model::{ChatId, Seq, SubagentId, WorkspaceId};

use super::at_work::{AtWork, tick};
use super::connection::RetrySite;
use super::drawing::row_of;
use super::{Model, events, find, outline};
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
    pub(super) first_prompt_saved: bool,
    pub(super) workspace_id: WorkspaceId,
    pub(super) chat_id: ChatId,
    /// The list's id, which differs between a chat and the subagent tab showing its work.
    pub(super) list_id: String,
    pub(super) reader: super::shown::Reading,
    pub(super) demand: super::shown::Demand,
    pub(super) chat: Arc<ChatControlState>,
    pub(super) meta: Option<Arc<ChatMeta>>,
    pub(super) background: Arc<BackgroundWork>,
    /// Every row of a frame is drawn from it, and everything else reads it, until the next catch up.
    pub(super) log: Arc<TranscriptLog>,
    pub(super) model: Rc<RefCell<Model>>,
    pub(super) linked: LinkedImages<Of>,
    pub(super) references: References<Of>,
    pub(super) texts: Texts,
    pub(super) selection: Selection,
    pub(super) list: TranscriptList,
    pub(super) setup: Option<super::SetupInChat>,
    pub(super) goal: Option<super::GoalInChat>,
    /// `None` for a subagent's work.
    pub(super) following: Option<super::standing::Following>,
    pub(super) ticking: Option<Task<()>>,
    pub(super) outline: outline::Outline,
    pub(super) asking: Option<Entity<QuestionPanel>>,
    /// How many questions wait behind the one in `asking`.
    pub(super) asked_after: usize,
    pub(super) finding: Option<Finding>,
    pub(super) passages: super::passages::Passages,
    pub(super) dictation_hints: Option<DictationHints>,
    /// The moving marks the rows leave room for, which [`Transcript::drawn`] paints, so their frames don't draw the
    /// transcript again.
    pub(super) moving: MovingMarks,
}

impl EventEmitter<TranscriptEvent> for Transcript {}

impl Transcript {
    /// Each subagent's call is drawn from its record, which `records` keeps, as it does the chat's other records while
    /// this shows it.
    pub fn new(hub: Hub, records: &RecordsFeed, chat: &ChatControlState, cx: &mut Context<Self>) -> Self {
        let at_work = AtWork::of(&records.snapshot(), chat, None, &BackgroundWork::default());
        Self::start(hub, records, chat, View::Own, at_work, cx)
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
        chat: &ChatControlState,
        subagent: SubagentId,
        cx: &mut Context<Self>,
    ) -> Self {
        let view = View::Subagent(subagent.clone());
        let transcript = Self::start(hub, records, chat, view, AtWork::default(), cx);
        transcript.model.borrow_mut().alone = Some(subagent);
        transcript
    }

    pub(super) fn start(
        hub: Hub,
        records: &RecordsFeed,
        chat: &ChatControlState,
        view: View,
        at_work: AtWork,
        cx: &mut Context<Self>,
    ) -> Self {
        let (list_id, following) = match &view {
            View::Subagent(call) => (format!("{}-{call}", chat.id), None),
            View::Own => (chat.id.to_string(), Some(super::standing::Following::default())),
        };
        let open = hub.open_transcript(&chat.id, view);
        let log = open.version();
        let this = cx.weak_entity();
        let texts = Texts::new(move |of, cx| {
            let _ = this.update(cx, |transcript, cx| transcript.redraw(of, cx));
        });
        let references = crate::references::of_transcript(chat.workspace_id.clone(), cx.weak_entity());
        references.links.follow_records(records.clone());
        let selection = Selection::new(texts.clone(), cx.focus_handle()).with_links(&references);
        let list = TranscriptList::new(selection.clone(), cx);
        list.set_rows(&log);
        let linked =
            LinkedImages::new(hub.clone(), ReadFrom::Chat(chat.id.clone()), Self::redraw_each(cx.weak_entity()));
        let ticking = tick(&at_work, cx);
        let model = Self::model_for(chat, records, &log, at_work);
        let reader = super::shown::Reading::start(open, records, cx);
        let mut result = Self {
            chat: Arc::new(chat.clone()),
            meta: None,
            background: Arc::default(),
            round: hub.round(),
            hub,
            read_only: false,
            first_prompt_saved: false,
            workspace_id: chat.workspace_id.clone(),
            chat_id: chat.id.clone(),
            list_id,
            reader,
            demand: super::shown::Demand { shown: true, needed: true, sends: 0 },
            log,
            model,
            linked,
            references,
            texts,
            selection,
            list,
            setup: None,
            goal: None,
            following,
            ticking,
            outline: outline::Outline::default(),
            asking: None,
            asked_after: 0,
            finding: None,
            passages: super::passages::Passages::default(),
            dictation_hints: None,
            moving: MovingMarks::default(),
        };
        result.show_work(cx);
        result.take_view(cx);
        result
    }

    fn model_for(
        chat: &ChatControlState,
        records: &RecordsFeed,
        log: &TranscriptLog,
        at_work: AtWork,
    ) -> Rc<RefCell<Model>> {
        let snapshot = records.snapshot();
        Rc::new(RefCell::new(Model {
            call_groups: crate::rows::repeated::CallGroups::of(log.groups()),
            claims: chat.agent.capabilities.clone(),
            tool_servers: snapshot.tool_server_names(chat),
            starts: snapshot.starts(&chat.id),
            records: snapshot,
            ..Model::with(at_work)
        }))
    }

    /// Cached, so it's drawn again only when it changes, with the marks that move at the end of the chat painted over
    /// it.
    pub fn drawn(this: &Entity<Self>, cx: &App) -> impl IntoElement {
        let chat = this.read(cx);
        let over = chat.moving.over();
        // A hub disconnect can hide the first-read action without a change to this chat’s own log.
        let view = if chat.retry_at(RetrySite::EmptyChat).is_some() {
            this.clone().into_any_element()
        } else {
            this.clone().cached(StyleRefinement::default().size_full()).into_any_element()
        };
        div().relative().size_full().child(view).child(over)
    }

    /// The first prompt can leave its preview as soon as this transcript has its requested window.
    pub fn current_window(&self) -> bool {
        self.log.window() == Some(self.reader.requested()) && self.log.complete()
    }

    pub fn log(&self) -> &TranscriptLog {
        &self.log
    }

    pub fn set_dictation_hints(&mut self, hints: impl for<'a> Fn(&'a App) -> Around<'a> + 'static) {
        self.dictation_hints = Some(Box::new(hints));
    }

    pub(crate) fn dictation_around<'a>(&'a self, cx: &'a App) -> Around<'a> {
        let around = self.dictation_hints.as_ref().map_or_else(Around::default, |hints| hints(cx));
        Around { chat: Some(&self.log), ..around }
    }

    pub fn chat_id(&self) -> &ChatId {
        &self.chat_id
    }

    pub fn list(&self) -> &TranscriptList {
        &self.list
    }

    /// Asks again for what failed on the one before, in case the connection was why. It's called whenever the chat
    /// or the records change.
    pub(super) fn caught_up_again(&mut self, cx: &mut Context<Self>) {
        let round = self.hub.round();
        if std::mem::replace(&mut self.round, round) == round {
            return;
        }
        self.passages = super::passages::Passages::default();
        self.clear_output_match(cx);
        self.restart_find(cx);
        self.model.borrow_mut().fresh_unavailable = false;
        self.model.borrow_mut().pictures.retain(|_, picture| !matches!(picture, Loaded::Unreadable));
        self.linked.caught_up_again(cx);
        // A row asks for its pictures as it's drawn, and the list keeps each row it has drawn until it's out of date.
        self.list.all_out_of_date();
        cx.notify();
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

    /// Takes the chat's newest log and tells the list what changed, so every frame until the next is drawn from a
    /// log whose changes the list has been told of.
    pub(super) fn catch_up(&mut self, cx: &mut Context<Self>) {
        let Some(reader) = self.reader.active().cloned() else { return };
        self.caught_up_again(cx);
        let (log, changes) = reader.catch_up();
        self.model.borrow_mut().call_groups.update(log.groups(), |rows| self.list.out_of_date(rows));
        self.list.relocate(|row| log.item_row(self.log.row(row)?.first()?.order.id));
        self.find_news(&log);
        let warning = self.retry_at(RetrySite::Tab);
        self.log = log;
        if self.first_prompt_saved && (self.current_window() || self.log.has_messages()) {
            self.first_prompt_saved = false;
        }
        if self.retry_at(RetrySite::Tab) != warning {
            cx.emit(TranscriptEvent::ViewChanged);
        }
        self.passages.retain(&self.log);
        let errors = reader.take_errors();
        self.list.set_rows(&self.log);
        self.place_setup();
        self.list.follow_prompt(|seq| self.log.outline_row(seq));
        self.follow_retry(cx);
        self.texts.let_go(&self.log, self.selection.held().as_ref());
        let mut model = self.model.borrow_mut();
        model.outputs.let_go(|seq| self.log.item_of(seq).is_some());
        let drawn = model.chips_drawn.get_mut();
        let before = drawn.len();
        drawn.retain(|(seq, _), _| self.log.item_of(*seq).is_some());
        if drawn.len() != before {
            model.follow_chips();
        }
        drop(model);
        if let Some(changed) = changes.rows {
            self.list.out_of_date(changed);
        }
        if changes.waiting {
            self.follow_requests(cx);
            self.follow_waits(cx);
        }
        self.go_on(cx);
        for error in errors {
            cx.emit(TranscriptEvent::Error(error.to_string()));
        }
        cx.notify();
    }

    /// The row stays where it is in the window, with the fold where it was clicked, as far as the chat's end lets it.
    pub(crate) fn set_open(&mut self, seq: Seq, key: ItemKey, fold: Fold, open: bool, cx: &mut Context<Self>) {
        if open {
            self.passages.retry(seq);
            if fold == Fold::Output && self.find_bar_open() {
                self.open_output_during_find(&key, cx);
            }
        } else {
            self.passages.close(&self.log, &key, fold);
        }
        if fold == Fold::Structured {
            self.find_changed();
        }
        self.model.borrow_mut().choose_fold(key, fold, open, &self.list);
        if let Some(row) = self.log.row_of(seq) {
            self.list.keep_still(row, open);
        }
        self.redraw(seq, cx);
    }

    /// The row stays where it is in the window, as far as the chat's end lets it.
    pub(crate) fn set_open_at_end(&mut self, key: ItemKey, fold: Fold, open: bool, cx: &mut Context<Self>) {
        self.model.borrow_mut().folds.choose(key, fold, open);
        self.list.keep_still(self.list.row_count().saturating_sub(1), open);
        self.redraw(Of::Tail, cx);
    }

    /// For when something besides the log changes what a row draws. The row is measured again, since it can be a
    /// different height.
    pub(crate) fn redraw(&self, of: impl Into<Of>, cx: &mut Context<Self>) {
        // One that isn't loaded isn't drawn either.
        self.redraw_rows(row_of(&self.log, self.list.row_count(), of.into()), cx);
    }

    pub(super) fn redraw_rows(&self, rows: impl IntoIterator<Item = usize>, cx: &mut Context<Self>) {
        for row in rows {
            self.list.out_of_date(row..row + 1);
        }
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
}
