use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div};
use look::{ButtonKind, ControlSize, IconSize, Space, Type, Typeset as _};
use protocol::capability::turns::GoalStatus;
use protocol::model::MessageId;

use super::heading::{Controls, detail};
use super::{Action, Bar, Indicator, Usage};
use crate::{CardLocation, CardReview, Response, TranscriptCard};

#[derive(Clone, PartialEq, Eq)]
pub struct Blocked {
    objective: SharedString,
    usage: Usage,
    waiting: bool,
}

impl Bar {
    pub fn blocked_card(&self) -> Option<(&MessageId, Blocked)> {
        if !self.offered || self.unsupported.is_some() {
            return None;
        }
        let goal = self.goal.as_ref().filter(|g| g.status == GoalStatus::Blocked)?;
        let reply = goal.reply.as_ref()?;
        Some((reply, Blocked::new(goal.objective.clone(), Usage::from(goal), self.pending.is_some())))
    }
}

impl Blocked {
    const INDICATOR: Indicator = Indicator::Status(GoalStatus::Blocked);

    pub(crate) fn new(objective: impl Into<SharedString>, usage: Usage, waiting: bool) -> Self {
        Self { objective: objective.into(), usage, waiting }
    }

    pub fn draw(
        &self,
        press: impl Fn(Action, &mut Window, &mut App) + 'static,
        window: &Window,
        cx: &App,
    ) -> look::Card {
        let controls = Controls::new(press, self.waiting, window);
        let size = ControlSize::Regular;
        let resume = look::button("resume-goal", ButtonKind::Main, size, "Resume goal");
        let actions = h_flex().w_full().gap(Space::Small);
        let (mut body, usage) = content(self.objective.clone(), self.usage, window, cx);
        let actions = if controls.handheld {
            body = body.child(usage);
            actions.justify_end()
        } else {
            actions.child(usage.flex_1())
        };
        let actions = actions.child(controls.clear(size)).child(controls.bind(resume, Action::Resume));
        card(Self::INDICATOR, body, Response::Waiting(actions), window, cx).id("goal-card")
    }

    pub fn review(&self, location: CardLocation, window: &Window, cx: &App) -> CardReview {
        let mark = Self::INDICATOR.icon(IconSize::Regular, window, cx);
        TranscriptCard::review("review-goal", mark, Self::INDICATOR.title(), self.objective.clone(), location)
    }
}

pub fn met(objective: impl IntoElement, usage: Usage, window: &Window, cx: &App) -> look::Card {
    let (body, usage) = content(objective, usage, window, cx);
    card(Indicator::Status(GoalStatus::Met), body.child(usage), Response::Summary, window, cx)
}

fn content(objective: impl IntoElement, usage: Usage, window: &Window, cx: &App) -> (Div, Div) {
    let body = v_flex().gap(Space::XSmall).child(div().typeset(Type::Body, window).child(objective));
    (body, detail(usage.text(), look::colors(cx).text_muted, window))
}

fn card(indicator: Indicator, body: Div, response: Response, window: &Window, cx: &App) -> look::Card {
    let mark = indicator.icon(IconSize::Large, window, cx);
    TranscriptCard::with_mark(mark, indicator.title(), body, response, window)
}
