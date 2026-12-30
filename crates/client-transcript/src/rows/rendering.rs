use std::cell::RefCell;
use std::rc::Rc;

use around::{Around, Closes, asks_questions, denied};
use client_core::transcript_log::{Drawn, End, Recorded, Row};
use client_ui::goals;
use client_ui::references::References;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement, SharedString, Stateful,
    Styled, WeakEntity, Window, div,
};
use look::{LineText, MovingMarks, Typeset as _};
use notices::{agent_exited, notice};
use prompt::{Prompt, prompt_bubble};
use protocol::attachment::Attachment;
use protocol::capability::turns::{GoalMet, OwnTurn};
use protocol::client::reader::{Body, Command, Delivery, Item as Entry};
use protocol::model::{ClientMessageId, PromptFrom, Seq, SpokenThrough};
use protocol::prompt::Prompt as SentPrompt;
use tail::{EndOfChat, Waiting, render_tail};

use super::{
    InRow, alone, around, asked, cache_rule, column, compaction, conversation_rule, failed_request, follow_news,
    message, mode, notices, own_turn, plan_card, prompt, tail, tools, turn_end, update_rule,
};
use crate::find::{FindLook, Marks};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::linked_images::LinkedImages;
use crate::selection::Selection;
use crate::texts::{Of, TextAt, Texts};
use crate::transcript::{Model, Transcript, TranscriptEvent};
use crate::{attachments, find};

/// Made once for each frame, since it's the same for every row.
pub(crate) struct Shared {
    pub(crate) tail: usize,
    pub(crate) list: crate::list::TranscriptList,
    pub(crate) this: WeakEntity<Transcript>,
    pub(crate) chat: protocol::model::ChatId,
    pub(crate) read_only: bool,
    pub(crate) worktree: Option<SharedString>,
    pub(crate) linked: LinkedImages<Of>,
    pub(crate) references: References<Of>,
    pub(crate) line_text: LineText,
    pub(crate) texts: Texts,
    pub(crate) selection: Selection,
    pub(crate) moving: MovingMarks,
    pub(crate) setup: Option<crate::transcript::SetupInChat>,
    pub(crate) goal: Option<crate::transcript::GoalInChat>,
    /// How far this device has read a reply out.
    pub(crate) speaking: Option<SpokenThrough>,
    pub(crate) hub: client_core::Hub,
}

impl Shared {
    pub(super) fn go_to(&self) -> impl Fn(client_ui::Destination, &mut App) + Clone + use<> {
        let this = self.this.clone();
        move |target, cx| {
            let _ = this.update(cx, |_, cx| cx.emit(TranscriptEvent::GoTo(target)));
        }
    }

    /// An unavailable sender still needs to be distinct from the person who answered.
    pub(super) fn sender(&self, chat: &client_ui::LiveChip, id: ElementId) -> look::Chip {
        let chip = self.chip(chat, id);
        if chat.destination().is_some() { chip } else { chip.label("Another chat") }
    }

    pub(super) fn chip(&self, live: &client_ui::LiveChip, id: ElementId) -> look::Chip {
        live.chip(id, self.go_to()).marks_painted_by(&self.moving)
    }
}

/// `place` is from the version of the log whose rows the list was last told of, which every row of a frame is drawn
/// from, so a frame draws each event in one place however much the log takes while it's drawn.
pub(crate) fn render_row(
    model: &Rc<RefCell<Model>>,
    place: &Drawn,
    shared: &Shared,
    ix: usize,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let tail = shared.tail;
    let find = model.borrow().find.clone();
    let drawn = match place {
        Drawn::Row(row) => render_events(model, *row, shared, &find, window, cx),
        Drawn::End(end) => render_end(model, end, shared, &find, window, cx),
    };
    let m = model.borrow();
    let drawn = crate::diagnostics::under_row(&m, place, drawn, &shared.this, window, cx);
    if m.alone.is_none() {
        let drawn = if let Some(setup) = shared.setup.as_ref().filter(|s| s.row == ix && ix != tail) {
            v_flex()
                .w_full()
                .child(drawn)
                .child(row().child(setup.controls().moving(&shared.moving)))
                .into_any_element()
        } else {
            drawn
        };
        if let Some(card) = shared.goal.as_ref().and_then(|goal| goal.in_row(ix, window, cx)) {
            return column(v_flex().w_full().child(card).child(drawn)).into_any_element();
        }
        return column(drawn).into_any_element();
    }
    // The subagent tab starts with what it was asked and ends with its report.
    let here = |of| list_row_of(of, tail) == Some(ix);
    let head = here(Of::Head).then(|| shared.texts.drawing(Of::Head, || alone::head(&m, shared, window, cx))).flatten();
    let foot = here(Of::Foot).then(|| shared.texts.drawing(Of::Foot, || alone::foot(&m, shared, window, cx))).flatten();
    column(v_flex().w_full().children(head).child(drawn).children(foot)).into_any_element()
}

/// The list row that draws `of`, but for an event's, which is where the log has it. In the subagent tab, its first row
/// draws the tab's head above what else it draws, and the tail its foot below.
pub(crate) fn list_row_of(of: Of, tail: usize) -> Option<usize> {
    match of {
        Of::Head => Some(0),
        Of::Tail | Of::Foot => Some(tail),
        Of::Event(_) | Of::Document(_) => None,
    }
}

fn render_end(
    model: &Rc<RefCell<Model>>,
    end: &End,
    shared: &Shared,
    find: &FindLook,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let waiting = tail::waiting(end, &model.borrow());
    for prompt in &waiting {
        if let Waiting::Recorded(event, around) = prompt {
            attachments::fetch_missing(model, &shared.this, Some(event.first().order.id.seq), around.images(), cx);
        }
    }
    let m = model.borrow();
    let end = EndOfChat {
        tail: end.tail,
        waiting: &waiting,
        at_work: &m.at_work,
        folds: &m.folds,
        heard: &m.heard,
        tool_servers: &m.tool_servers,
    };
    shared.texts.drawing(Of::Tail, || render_tail(&end, shared, find, window, cx))
}

fn render_events(
    model: &Rc<RefCell<Model>>,
    row: Row,
    shared: &Shared,
    find: &FindLook,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let mut events = events_in(row).peekable();
    let Some(first) = events.next() else { return empty() };
    let mut render = |event: Recorded| {
        let (item, seq) = (event.first(), event.drawing_seq());
        if !drawn_in_row(item) || alone::said_in_report(&model.borrow()).contains(&item.order.id.seq) {
            return shared.texts.drawing(Of::Event(seq), empty);
        }
        let around = Around::read(shared.speaking.as_ref(), &model.borrow(), event);
        attachments::fetch_missing(model, &shared.this, Some(item.order.id.seq), around.images(), cx);
        let at = TextAt::only(seq, 0);
        shared.texts.drawing(Of::Event(seq), || render_item(event, &around, at, shared, find, window, cx))
    };
    let first = render(first);
    if events.peek().is_none() {
        return first;
    }
    v_flex().w_full().child(first).children(events.map(render)).into_any_element()
}

/// A prompt that was settled here already has the settlement's place among the texts.
pub(super) fn events_in(row: Row<'_>) -> impl Iterator<Item = Recorded<'_>> {
    row.events().filter(|event| !matches!(event.first().body, Body::PromptTaken { .. } | Body::PromptDropped { .. }))
}

pub(super) fn drawn_in_row(item: &Entry) -> bool {
    let waiting = matches!(item.body, Body::UserPrompt { .. }) && item.delivery == Delivery::Waiting;
    !waiting && !::transcript::has_no_line(item)
}

pub(super) fn row() -> Div {
    v_flex().w_full().pb(client_ui::chat_column::ROW_GAP).gap(look::Space::Small)
}

pub(super) fn empty() -> AnyElement {
    div().into_any_element()
}

pub(crate) const RULE_ICON: look::IconSize = look::IconSize::Small;

pub(super) fn rule_row(middle: impl IntoElement) -> AnyElement {
    row().pt(look::Space::Small).child(rule_across(middle)).into_any_element()
}

pub(super) fn rule_across(middle: impl IntoElement) -> look::Line {
    look::line().middle(middle)
}

pub(super) fn rule_middle(id: impl Into<ElementId>, window: &Window, cx: &App) -> Stateful<Div> {
    h_flex()
        .id(id)
        .flex_none()
        .gap(look::Space::Small)
        .px(look::Space::Small)
        .py(look::Space::XSmall)
        .typeset(look::Type::Detail, window)
        .text_color(look::colors(cx).text_faint)
}

pub(super) fn muted_line(text: impl Into<SharedString>, window: &Window, cx: &App) -> AnyElement {
    row()
        .child(div().typeset(look::Type::Detail, window).text_color(look::colors(cx).text_faint).child(text.into()))
        .into_any_element()
}

fn denied_line(closes: &Closes, window: &Window, cx: &App) -> AnyElement {
    match closes {
        Closes::ForASubagent { tool, subagent } => muted_line(format!("Denied {tool} for {subagent}"), window, cx),
        Closes::Unsaid | Closes::SaidElsewhere => muted_line("Denied", window, cx),
    }
}

/// A prompt's text goes at `prompt_at`, and the texts of any other event by its place in the log.
pub(super) fn render_item(
    message: Recorded,
    around: &Around,
    prompt_at: TextAt,
    shared: &Shared,
    find: &FindLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let item = message.first();
    let (seq, body) = (item.order.id.seq, &item.body);
    // The pending card replaces the notice older apps see at this sequence.
    if let Some(card) = &around.server_card {
        return super::row().child(card.clone()).into_any_element();
    }
    match body {
        ::transcript::no_line!() => empty(),
        Body::QuestionAsked { .. } => asked::draw(seq, around, shared, window, cx),
        Body::ApprovalRequested { .. } => approval(item, around, shared, window, cx),
        Body::Command(command) => remote_command(seq, command, around, shared, find, window, cx),
        Body::RequestFailed { failure, .. } => failed_request::card(seq, failure, around, shared, find, window, cx),
        Body::AgentCompacted { .. } => compaction::of(seq, body, around, shared, window, cx),
        Body::GoalBlocked { goal, resolution: Some(resolution) } => {
            super::goal::Stop::new(goal, *resolution).draw(seq, around.open, shared, find, window, cx)
        }
        Body::GoalMet(goal) => goal_met(seq, goal, find, window, cx),
        Body::ModelRerouted(route) => super::reroute_line(seq, around.agent.as_deref(), route, window, cx),
        Body::CacheExpired { idle_ms, read_tokens, written_tokens } => {
            cache_rule::line(seq, *idle_ms, *read_tokens, *written_tokens, window, cx)
        }
        Body::AgentStarted { build: Some(build), previous_build: Some(from), .. } => {
            update_rule::line(seq, from, build, window, cx)
        }
        Body::AgentChanged { from_name, to_name, .. } => {
            row().child(super::agent_change::agent_change(from_name, to_name, window, cx)).into_any_element()
        }
        Body::ConversationStarted { .. } => conversation_rule::line(seq, item.recorded_at_ms, window, cx),
        Body::UserPrompt { client_msg_id, prompt, from } => {
            prompted((seq, client_msg_id.as_ref(), prompt, from), around, prompt_at, shared, find, window, cx)
        }
        Body::Assistant { .. } | Body::AgentUser { .. } => message::draw(message, around, shared, find, window, cx),
        Body::TurnEnded { .. } => turn_end::line(item, &shared.chat, around, find, window, cx),
        // A question's line says what became of it, and so does a denied call's, as `Closes` says.
        Body::ApprovalResolved { decision, .. } => match decision {
            _ if matches!(around.closes, Closes::SaidElsewhere) => empty(),
            None => muted_line("Approval cancelled", window, cx),
            Some(_) if denied(body) => denied_line(&around.closes, window, cx),
            Some(_) => empty(),
        },
        Body::AgentMode { mode, from } => muted_line(mode::mode_change(*from, *mode), window, cx),
        Body::AgentExited { reason, stderr_tail, .. } => agent_exited(seq, *reason, stderr_tail, find, window, cx),
        Body::Notice { level, message } => notice(item, *level, message, shared, find, window, cx),
        Body::OwnTurn(OwnTurn::TaskEnded { ended }) => own_turn::lines(item, ended, around, shared, cx),
    }
}

fn remote_command(
    seq: Seq,
    command: &Command,
    around: &Around,
    shared: &Shared,
    find: &FindLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let key = ItemKey::Event(seq, 0);
    let toggle = tools::Toggle {
        seq,
        key: &key,
        background: None,
        fold: Fold::Output,
        excerpt: false,
        open: around.open,
        shared,
        find,
        in_row: InRow::Own(0),
    };
    super::remote_command::draw(command, around.review, &toggle, window, cx)
}

fn approval(item: &Entry, around: &Around, shared: &Shared, window: &Window, cx: &App) -> AnyElement {
    let (seq, body) = (item.order.id.seq, &item.body);
    if let Body::ApprovalRequested { request, .. } = body
        && let protocol::capability::approvals::Asks::Server(request) = &request.asks
    {
        return super::server_history::draw(request, item, around, shared, window, cx);
    }
    if asks_questions(body) {
        return asked::draw(seq, around, shared, window, cx);
    }
    if super::computer::is_request(body) {
        return super::computer::card(seq, body, around, shared, window, cx);
    }
    if let Some(change) = super::settings_change(body) {
        return super::settings_change::card(seq, (body, change), around, shared, window, cx);
    }
    plan_card(seq, body, around.approval_open(), shared)
}

fn goal_met(seq: Seq, goal: &GoalMet, find: &FindLook, window: &Window, cx: &App) -> AnyElement {
    let key = ItemKey::Event(seq, 0);
    let marks = find.marks(&(key.clone(), find::Part::GoalMet), &goal.objective);
    let objective = find::marked(goal.objective.clone().into(), &marks, &[], None);
    let card = goals::met(objective, goal.into(), window, cx).id(key.element(&find::Part::GoalMet.name()));
    row().child(card).into_any_element()
}

/// What the hub wrote to tell the agent the person's answer to a proposal, or news of a follow, is drawn as a line
/// saying so, and anything else as something said, at `at`: by another chat's agent with that chat's chip, and
/// otherwise by the person.
fn prompted(
    (seq, client_msg_id, prompt, from): (Seq, Option<&ClientMessageId>, &SentPrompt<Attachment>, &PromptFrom),
    around: &Around,
    at: TextAt,
    shared: &Shared,
    find: &FindLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    if let Some(answers) = &around.answers {
        return tools::proposal::answered(seq, answers, &around.prompt, find, shared, window, cx);
    }
    let key = ItemKey::prompt(seq, client_msg_id);
    if let PromptFrom::FreshContext = from {
        let missed = (key.element("fresh-retry-missed"), "This never reached the agent.");
        let line = super::fresh_context(key.element("restarted-fresh"), window, cx);
        return super::line::hubs_prompt(line, &around.prompt, missed, window, cx).into_any_element();
    }
    if let PromptFrom::Follow { news, .. } = from {
        return follow_news::line(seq, &key, (news, &prompt.text), around, shared, window, cx);
    }
    let text = Prompt { text: &prompt.text, spoken: prompt.spoken, find, at, sent_by: around.prompt_chip.as_ref() };
    let resend = (*from == PromptFrom::Person && !shared.read_only).then_some(seq);
    prompt_bubble(&key, text, &around.carried, Some((&around.prompt, resend)), shared, window, cx)
}

pub(super) fn colored_line(text: String, color: Hsla, window: &Window) -> AnyElement {
    row().child(div().typeset(look::Type::Body, window).text_color(color).child(text)).into_any_element()
}

pub(super) fn marked_line(text: String, marks: &Marks, color: Hsla, window: &Window) -> AnyElement {
    row()
        .child(div().typeset(look::Type::Body, window).text_color(color).child(find::marked(
            text.into(),
            marks,
            &[],
            None,
        )))
        .into_any_element()
}
