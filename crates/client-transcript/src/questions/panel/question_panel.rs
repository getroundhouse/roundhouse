use std::time::{Duration, Instant};

use asks::Asks;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{
    App, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, WeakEntity, Window, div,
};
use look::{InRegion as _, Region, Shaped as _};
use protocol::capability::approvals::Decision;
use protocol::capability::asking::{Question, QuestionAnswer};
use protocol::capability::setup::ServerName;
use protocol::model::{ApprovalId, SubagentId};
use typing::Other;

use super::super::choice::{Choice, next_unanswered};
use super::{asks, heading, options, pager, typing};
use crate::transcript::Transcript;

/// Longer than the gap between keys while typing, so the end of something typed in the composer as the question came
/// can't answer it, and shorter than it takes to read a question.
pub(crate) const SETTLE: Duration = Duration::from_millis(500);

pub struct QuestionPanel {
    pub(crate) links: client_ui::references::Links<()>,
    pub(super) transcript: WeakEntity<Transcript>,
    pub(super) approval_id: ApprovalId,
    pub(super) asks: Asks,
    /// `None` for the agent itself.
    pub(super) asked_by: Option<SubagentId>,
    pub(super) around: AroundRequest,
    pub(super) asked: Vec<Asked>,
    pub(super) showing: usize,
    pub(super) focus: FocusHandle,
    /// Keys before this are taken as typing that was meant for the composer, and each one pushes it back. Choosing
    /// anything ends it, since that's the person turning to the question.
    pub(super) quiet_until: Instant,
    /// It has answered, so the arrow and the keys wait for the hub rather than answering again.
    pub(super) answered: bool,
    pub(super) dictation_enabled: bool,
    pub(super) after_dictation: dictation_ui::Pending<super::dictating::Then>,
}

/// All of which can change while it waits, so the transcript passes each on as it does.
#[derive(Default, PartialEq, Eq)]
pub(crate) struct AroundRequest {
    /// As the person calls it.
    pub(crate) server: Option<String>,
    /// As its record says.
    pub(crate) asker: Option<String>,
    pub(crate) more_waiting: usize,
}

pub(super) struct Asked {
    pub(super) question: Question,
    pub(super) choice: Choice,
    /// Made the first time the question shows, since an input needs the window.
    pub(super) other: Option<Other>,
    pub(super) scroll: ScrollHandle,
}

impl Asked {
    pub(super) fn typed(&self, cx: &App) -> String {
        self.other.as_ref().map_or_default(|other| other.text(cx))
    }

    pub(super) fn answer(&self, cx: &App) -> Option<QuestionAnswer> {
        self.choice.answer(&self.typed(cx))
    }
}

impl QuestionPanel {
    pub(crate) fn can_type(&self) -> bool {
        self.asks.can_type(0)
    }

    pub(crate) fn new(
        transcript: WeakEntity<Transcript>,
        approval_id: ApprovalId,
        asks: Asks,
        asked_by: Option<SubagentId>,
        cx: &mut Context<Self>,
    ) -> Self {
        let questions = asks.questions().into_iter();
        let asked = questions
            .map(|question| Asked { question, choice: Choice::default(), other: None, scroll: ScrollHandle::new() })
            .collect();
        Self {
            links: client_ui::references::Links::for_editor(cx),
            transcript,
            approval_id,
            asks,
            asked_by,
            around: AroundRequest::default(),
            asked,
            showing: 0,
            focus: cx.focus_handle(),
            quiet_until: cx.background_executor().now() + SETTLE,
            answered: false,
            dictation_enabled: false,
            after_dictation: dictation_ui::Pending::default(),
        }
    }

    pub fn approval_id(&self) -> &ApprovalId {
        &self.approval_id
    }

    pub(crate) fn asked_by(&self) -> Option<&SubagentId> {
        self.asked_by.as_ref()
    }

    /// The server that asks, as its agent calls it.
    pub(crate) fn server(&self) -> Option<&ServerName> {
        self.asks.server()
    }

    pub(crate) fn set_around(&mut self, around: AroundRequest, cx: &mut Context<Self>) {
        if self.around != around {
            self.around = around;
            cx.notify();
        }
    }

    pub(crate) fn not_answered(&mut self, cx: &mut Context<Self>) {
        self.answered = false;
        self.set_dictation_enabled(self.dictation_enabled, cx);
        cx.notify();
    }

    pub(super) fn answers_so_far(&self, cx: &App) -> Vec<Option<QuestionAnswer>> {
        self.asked.iter().map(|asked| asked.answer(cx)).collect()
    }

    fn next_unanswered(&self, cx: &App) -> Option<usize> {
        next_unanswered(&self.asked, self.showing, |asked| asked.answer(cx).is_some())
    }

    /// Chooses `option` in the question showing. With one answer allowed, that answers it, so the next question without
    /// an answer shows.
    pub(super) fn pick(&mut self, option: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asked) = self.asked.get_mut(self.showing) else { return };
        if option >= asked.question.options.len() {
            return;
        }
        let multiple = asked.question.several();
        asked.choice.pick(option, multiple);
        self.answering(true, cx);
        let next = if multiple { None } else { self.next_unanswered(cx) };
        self.show(next.unwrap_or(self.showing), window, cx);
    }

    pub(super) fn toggle_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asked) = self.asked.get_mut(self.showing) else { return };
        let has_text = !asked.typed(cx).trim().is_empty();
        asked.choice.toggle_typed(has_text);
        self.answering(true, cx);
        self.show(self.showing, window, cx);
    }

    pub(super) fn show(&mut self, q: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.end_dictation(cx);
        if q < self.asked.len() {
            self.showing = q;
        }
        self.set_dictation_enabled(self.dictation_enabled, cx);
        self.quiet_until = cx.background_executor().now();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(q) = self.showing.checked_add_signed(by) {
            self.show(q, window, cx);
        }
    }

    /// Shows the next question without an answer, and once they all have one, sends them.
    pub(super) fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.once_dictated(super::dictating::Then::GoOn, cx) {
            return;
        }
        match self.next_unanswered(cx) {
            Some(q) => self.show(q, window, cx),
            None => self.send(cx),
        }
    }

    /// A question left without one is sent with nothing in it, so the agent can tell.
    pub(super) fn send(&mut self, cx: &mut Context<Self>) {
        if self.once_dictated(super::dictating::Then::Send, cx) {
            return;
        }
        let answered = self.answers_so_far(cx);
        if self.answered || answered.iter().all(Option::is_none) {
            return;
        }
        let answers: Vec<_> = answered.into_iter().map(Option::unwrap_or_default).collect();
        if let Some(decision) = self.asks.decision(answers.clone()) {
            self.typed_sent(&answers, cx);
            self.answer(decision, cx);
        }
    }

    pub(super) fn skip(&mut self, cx: &mut Context<Self>) {
        if let Some(skipped) = self.asks.skipped().filter(|_| !self.answered) {
            self.answer(skipped, cx);
        }
    }

    pub(super) fn answer(&mut self, decision: Decision, cx: &mut Context<Self>) {
        self.end_dictation(cx);
        self.answered = true;
        self.set_dictation_enabled(self.dictation_enabled, cx);
        let approval_id = self.approval_id.clone();
        let _ = self.transcript.update(cx, |t, cx| t.answer_approval(approval_id, decision, cx));
        // The hub lets go of what it kept as the question is answered, so it's still there if the answer can't be sent.
        cx.notify();
    }

    /// Takes the panel's keys, such as a number to choose an option, only while the panel has focus rather than its
    /// typing row. Until the question settles, they do nothing.
    pub(super) fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if !self.focus.is_focused(window) || keystroke.modifiers.modified() {
            return;
        }
        let now = cx.background_executor().now();
        if now < self.quiet_until {
            self.quiet_until = now + SETTLE;
            cx.stop_propagation();
            return;
        }
        match keystroke.key.as_str() {
            "enter" => self.go_on(window, cx),
            "left" => self.step(-1, window, cx),
            "right" => self.step(1, window, cx),
            "0" => self.type_other(window, cx),
            key => {
                let rows = self.asked.get(self.showing).map_or(0, |asked| asked.question.options.len());
                match key.parse::<usize>() {
                    Ok(number @ 1..=9) if number <= rows => self.pick(number - 1, window, cx),
                    // A number with no row chooses nothing, and is still the panel's key.
                    Ok(1..=9) => self.typed_past(cx),
                    // A key that types a character is one character long, or the space bar. Tab and the like aren't.
                    _ if key.chars().count() == 1 || key == "space" => return self.typed_past(cx),
                    _ => return,
                }
            }
        }
        cx.stop_propagation();
    }

    /// Someone typing who may not have seen what's asked. What's typed in the typing row stays chosen, since that was
    /// typed here.
    pub(super) fn typed_past(&mut self, cx: &mut Context<Self>) {
        if !self.asks.typing_takes_back_what_is_chosen() {
            return;
        }
        if let Some(asked) = self.asked.get_mut(self.showing) {
            asked.choice.take_back_options();
        }
        self.quiet_until = cx.background_executor().now() + SETTLE;
        self.answering(true, cx);
        cx.notify();
    }
}

impl Focusable for QuestionPanel {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for QuestionPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let edge = look::colors(cx).edge;
        let answered = self.answers_so_far(cx);
        let live = self.dictation().is_some_and(|field| field.read(cx).has_live_words());
        let ready = !self.answered && (live || answered.iter().any(Option::is_some));
        let q = self.showing;
        let question = self.asked.get(q).map(|asked| &asked.question);
        let heading = heading::heading(self, question, window, cx);
        let detail = self.asks.detail(window, cx);
        let pager = pager::pager(self, &answered, window, cx)
            .or_else(|| pager::more_waiting(self.around.more_waiting, window, cx));
        self.links.drawing(cx);
        let options = if let Some(asked) = self.asked.get(q) {
            // The input scrolls to its caret. Live words sit below it in the scrolling list.
            if live {
                asked.scroll.scroll_to_bottom();
            }
            self.other(q, window, cx);
            Some(options::list(self, window, cx))
        } else {
            None
        };
        // The composer's Send, since this is in the composer's place.
        let send =
            look::icon_button("question-send", look::ButtonKind::Main, look::ControlSize::Small, IconName::ArrowUp)
                .tooltip(if self.asked.len() > 1 { "Send answers" } else { "Send answer" })
                .off(!ready)
                .on_click(cx.listener(|this, _, _, cx| this.send(cx)));
        let controls = self
            .dictation()
            .and_then(|field| dictation_ui::Field::controls(field, look::ControlSize::Small, window, cx));
        let footer = match controls {
            Some(controls) => controls.into_any_element(),
            None => h_flex()
                .w_full()
                .items_center()
                .gap(look::Space::Small)
                .child(div().flex_1().min_w_0().children(pager))
                .child(send)
                .into_any_element(),
        };
        v_flex()
            .region(Region::Question)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .w_full()
            .p(look::Space::Medium)
            .gap(look::Space::Medium)
            // The composer's corners, and the thin edge around the pane's own surface rather than a card's amber, since
            // being in the composer's place already says it's your turn.
            .corners(look::Corner::Card)
            .border(look::EDGE)
            .border_color(edge)
            .child(heading)
            .children(detail)
            .children(options)
            .child(footer)
    }
}
