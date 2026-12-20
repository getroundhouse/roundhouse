use std::cell::RefCell;
use std::rc::Rc;

use around::{Around, Closes, asks_questions, denied};
use client_core::session_log::{PromptAt, Row, SessionLog};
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
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{ClientMessageId, PromptFrom, Seq};
use protocol::prompt::Prompt as SentPrompt;
use protocol::tail::Tail;
use tail::{EndOfChat, Waiting, render_tail};

use super::{
    alone, around, asked, cache_rule, column, compaction, conversation_rule, failed_request, follow_news, message,
    mode, notices, own_turn, plan_card, prompt, tail, tools, turn_end, update_rule,
};
use crate::find::{FindLook, Marks};
use crate::item_key::ItemKey;
use crate::linked_images::LinkedImages;
use crate::selection::Selection;
use crate::texts::{Of, TextAt, Texts};
use crate::transcript::{Model, Transcript, TranscriptEvent};
use crate::{attachments, find};

#[derive(Clone, Copy)]
pub(crate) struct Item {
    pub(crate) ix: usize,
    pub(crate) tail: usize,
}

/// Made once for each frame, since it's the same for every row.
pub(crate) struct Shared {
    pub(crate) this: WeakEntity<Transcript>,
    pub(crate) linked: LinkedImages<Of>,
    pub(crate) references: References<Of>,
    pub(crate) line_text: LineText,
    pub(crate) texts: Texts,
    pub(crate) selection: Selection,
    pub(crate) moving: MovingMarks,
    pub(crate) goal: Option<crate::transcript::GoalInChat>,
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

/// `log` is the version whose rows the list was last told of, which every row of a frame is drawn from, so a frame
/// draws each event in one place however much the log takes while it's drawn.
pub(crate) fn render_row(
    model: &Rc<RefCell<Model>>,
    log: &SessionLog,
    shared: &Shared,
    item: Item,
    window: &Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let Item { ix, tail } = item;
    let drawn = render_row_inner(model, log, shared, item, window, cx)?;
    let m = model.borrow();
    let drawn = crate::diagnostics::with_row(&m, log, ix, drawn, &shared.this, window, cx);
    if m.alone.is_none() {
        if let Some(card) = shared.goal.as_ref().and_then(|goal| goal.in_row(ix, window, cx)) {
            return Some(column(v_flex().w_full().child(card).child(drawn)).into_any_element());
        }
        return Some(column(drawn).into_any_element());
    }
    // The subagent tab starts with what it was asked and ends with its report.
    let here = |of| list_row_of(of, tail) == Some(ix);
    let head = here(Of::Head).then(|| shared.texts.drawing(Of::Head, || alone::head(&m, shared, window, cx))).flatten();
    let foot = here(Of::Foot).then(|| shared.texts.drawing(Of::Foot, || alone::foot(&m, shared, window, cx))).flatten();
    Some(column(v_flex().w_full().children(head).child(drawn).children(foot)).into_any_element())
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

#[expect(clippy::large_enum_variant, reason = "made for a row, and drawn at once")]
enum Shown<'a> {
    Tail(&'a Tail, Vec<Waiting>),
    /// The event it draws, for a prompt, is the one the row's event settled.
    Event(Seq, &'a SessionEvent, Around),
    Unloaded,
    /// Such as the subagent's last words, which its report says, or a prompt, drawn where the agent took it or at the
    /// end.
    Elsewhere(Seq),
}

fn render_row_inner(
    model: &Rc<RefCell<Model>>,
    log: &SessionLog,
    shared: &Shared,
    item: Item,
    window: &Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let Item { ix, tail } = item;
    let find = model.borrow().find.clone();
    let shown = {
        let m = model.borrow();
        if ix >= tail { Shown::Tail(log.tail(), tail::waiting(log, &m)) } else { Shown::of(log, &m, ix) }
    };
    render_shown(model, shared, &find, shown, window, cx)
}

// Grouping, Find and drawing all skip these events. A shared pattern keeps render_event exhaustive.
macro_rules! no_line {
    () => {
        EventBody::GoalBlocked { resolution: None, .. }
            | EventBody::GoalResolved { .. }
            | EventBody::QuestionWithdrawn { .. }
            | EventBody::UserPrompt { from: PromptFrom::QuestionReply { .. }, .. }
            | EventBody::PromptTaken { .. }
            | EventBody::PromptDropped { .. }
            | EventBody::ToolCallDropped { .. }
            | EventBody::AgentStarted { build: None, .. }
            | EventBody::AgentStarted { previous_build: None, .. }
            | EventBody::AgentInit { .. }
            | EventBody::AgentState { .. }
            | EventBody::AgentTasks { .. }
            | EventBody::OwnTurn(
                OwnTurn::Scheduled
                    | OwnTurn::Goal
                    | OwnTurn::SubagentMessage
                    | OwnTurn::AfterCompaction
                    | OwnTurn::ServerFailed
                    | OwnTurn::Unknown,
            )
            | EventBody::AgentLimits { .. }
            | EventBody::SubagentStarted { .. }
            | EventBody::SubagentContext { .. }
            | EventBody::SubagentEnded { .. }
            | EventBody::TaskChanged { .. }
            | EventBody::AgentOther { .. }
            | EventBody::CompactionAsked { .. }
            | EventBody::AgentCompacting { .. }
            | EventBody::Diagnostic { .. }
            | EventBody::Unknown
    };
}

/// A prompt can take the row of a settlement that otherwise draws nothing.
pub(super) fn drawn_in_row<'a>(log: &'a SessionLog, event: &'a SessionEvent) -> Option<&'a SessionEvent> {
    let elsewhere = matches!(event.body, EventBody::UserPrompt { .. }) && log.prompt_at(event.seq) != PromptAt::Own;
    let drawn = log.prompt_settled_in(event).unwrap_or(event);
    (!elsewhere && !matches!(drawn.body, no_line!())).then_some(drawn)
}

impl<'a> Shown<'a> {
    fn of(log: &'a SessionLog, m: &Model, row: usize) -> Self {
        match log.row(row) {
            Row::Event(event) if alone::repeats_report(log, m, row) => Shown::Elsewhere(event.seq),
            Row::Event(event) => match drawn_in_row(log, event) {
                Some(drawn) => Shown::Event(event.seq, drawn, Around::read(log, m, drawn.seq, &drawn.body)),
                None => Shown::Elsewhere(event.seq),
            },
            Row::Unloaded => Shown::Unloaded,
        }
    }
}

fn render_shown(
    model: &Rc<RefCell<Model>>,
    shared: &Shared,
    find: &FindLook,
    shown: Shown,
    window: &Window,
    cx: &mut App,
) -> Option<AnyElement> {
    Some(match shown {
        Shown::Tail(tail, waiting) => {
            for prompt in &waiting {
                if let Waiting::Recorded(event, around) = prompt {
                    attachments::fetch_missing(model, &shared.this, Some(event.seq), around.images(), cx);
                }
            }
            let m = model.borrow();
            let (at_work, folds, heard) = (&m.at_work, &m.folds, &m.heard);
            let end = EndOfChat { tail, waiting: &waiting, at_work, folds, heard, tool_servers: &m.tool_servers };
            shared.texts.drawing(Of::Tail, || render_tail(&end, shared, find, window, cx))
        }
        // Each text an event's row no longer draws is hidden, such as one in a fold that's been closed, or all of
        // them once it's drawn elsewhere.
        Shown::Event(row, event, around) => {
            attachments::fetch_missing(model, &shared.this, Some(event.seq), around.images(), cx);
            let prompt_at = TextAt::only(row, 0);
            shared.texts.drawing(Of::Event(row), || render_event(event, &around, prompt_at, shared, find, window, cx))
        }
        Shown::Elsewhere(seq) => shared.texts.drawing(Of::Event(seq), empty),
        Shown::Unloaded => return None,
    })
}

pub(super) fn row() -> Div {
    v_flex().w_full().pb(look::Space::Large).gap(look::Space::Small)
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
pub(super) fn render_event(
    event: &SessionEvent,
    around: &Around,
    prompt_at: TextAt,
    shared: &Shared,
    find: &FindLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let (seq, body) = (event.seq, &event.body);
    match body {
        // Said in a later failure's card, which hosts the failures in a row.
        _ if around.failures.in_a_later_card() => empty(),
        no_line!() => empty(),
        EventBody::QuestionAsked { .. } => asked::draw(seq, around, shared, window, cx),
        EventBody::ApprovalRequested { .. } => approval(event, around, shared, window, cx),
        // The compaction says all there is of what asked for it, and of a turn that was only it, and a failed
        // request's card all there is of the turn that failed on it.
        EventBody::TurnEnded { only_compacted: true, .. } | EventBody::TurnEnded { request_failed: true, .. } => {
            empty()
        }
        EventBody::RequestFailed { failure, .. } => {
            failed_request::card(seq, failure, around, shared, find, window, cx)
        }
        EventBody::AgentCompacted { .. } => compaction::of(seq, body, around, shared, window, cx),
        EventBody::GoalBlocked { goal, resolution: Some(resolution) } => {
            super::goal::Stop::new(goal, *resolution).draw(seq, around.open, shared, find, window, cx)
        }
        EventBody::GoalMet(goal) => goal_met(seq, goal, find, window, cx),
        EventBody::ModelRerouted(route) => super::reroute_line(seq, around.agent.as_deref(), route, window, cx),
        EventBody::CacheExpired { idle_ms, read_tokens, written_tokens } => {
            cache_rule::line(seq, *idle_ms, *read_tokens, *written_tokens, window, cx)
        }
        EventBody::AgentStarted { build: Some(build), previous_build: Some(from), .. } => {
            update_rule::line(seq, from, build, window, cx)
        }
        EventBody::AgentChanged { from_name, to_name, .. } => {
            row().child(super::agent_change::agent_change(from_name, to_name, window, cx)).into_any_element()
        }
        EventBody::ConversationStarted { .. } => conversation_rule::line(seq, event.ts_ms, window, cx),
        EventBody::UserPrompt { client_msg_id, prompt, from } => {
            prompted((seq, client_msg_id.as_ref(), prompt, from), around, prompt_at, shared, find, window, cx)
        }
        EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } => {
            message::draw(seq, blocks, around, shared, find, window, cx)
        }
        EventBody::TurnEnded { .. } => turn_end::line(event, around, find, window, cx),
        // A question's line says what became of it, and so does a denied call's, as `Closes` says.
        EventBody::ApprovalResolved { decision, .. } => match decision {
            _ if matches!(around.closes, Closes::SaidElsewhere) => empty(),
            None => muted_line("Approval cancelled", window, cx),
            Some(_) if denied(body) => denied_line(&around.closes, window, cx),
            Some(_) => empty(),
        },
        EventBody::AgentMode { mode } => muted_line(mode::mode_change(around.mode_before, *mode), window, cx),
        EventBody::AgentExited { reason, stderr_tail, .. } => agent_exited(seq, *reason, stderr_tail, find, window, cx),
        EventBody::Notice { level, message, .. } => notice(seq, *level, message, shared, find, window, cx),
        EventBody::OwnTurn(OwnTurn::TaskEnded { ended }) => own_turn::lines(event, ended, around, shared, cx),
    }
}

fn approval(event: &SessionEvent, around: &Around, shared: &Shared, window: &Window, cx: &App) -> AnyElement {
    let (seq, body) = (event.seq, &event.body);
    if asks_questions(body) {
        return asked::draw(seq, around, shared, window, cx);
    }
    if super::image_request(body) {
        return super::project_change::card(seq, body, around.approval_open, shared, window, cx);
    }
    plan_card(seq, body, around.approval_open, shared)
}

fn goal_met(seq: Seq, goal: &GoalMet, find: &FindLook, window: &Window, cx: &App) -> AnyElement {
    let key = ItemKey::Event(seq, 0);
    let marks = find.marks(&(key.clone(), find::Part::GoalMet), &goal.objective);
    let objective = find::marked(goal.objective.clone().into(), &marks, &[], None);
    let card = goals::met(objective, goal.into(), window, cx).id(find::Part::GoalMet.element(&key));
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
        return tools::proposal::answered(seq, answers, around.prompt, shared, window, cx);
    }
    let key = ItemKey::prompt(seq, client_msg_id);
    if let PromptFrom::FreshContext = from {
        let missed = (key.element("fresh-retry-missed"), "The agent stopped before it could continue.");
        let line = super::fresh_context(key.element("restarted-fresh"), window, cx);
        return super::line::hubs_prompt(line, around.prompt, missed, window, cx).into_any_element();
    }
    if let PromptFrom::Follow { news, .. } = from {
        return follow_news::line(seq, &key, (news, &prompt.text), around, shared, window, cx);
    }
    let text = Prompt { text: &prompt.text, spoken: prompt.spoken, find, at, sent_by: around.prompt_chip.as_ref() };
    prompt_bubble(&key, text, &around.carried, Some(around.prompt), shared, window, cx)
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
