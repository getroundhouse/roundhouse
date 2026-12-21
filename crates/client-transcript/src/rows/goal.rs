//! A resolved stop is read at the point where the agent asked for help.

use client_ui::goals::Usage;
use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div};
use look::{Space, Type, Typeset as _};
use protocol::capability::turns::{Goal, GoalAction, GoalResolution};
use protocol::model::Seq;

use super::tools::Toggle;
use super::{CallLine, InRow, Shared, call_line, line, row};
use crate::find::{self, FindLook};
use crate::folds::Fold;
use crate::item_key::ItemKey;

const TITLE: &str = "Goal was blocked";

pub(crate) struct Stop {
    pub(crate) objective: SharedString,
    pub(crate) usage: Usage,
    pub(crate) resolution: GoalResolution,
}

impl Stop {
    pub(super) fn new(goal: &Goal, resolution: GoalResolution) -> Self {
        Self { objective: goal.objective.clone().into(), usage: goal.into(), resolution }
    }

    pub(crate) fn line(&self, id: impl Into<ElementId>) -> CallLine {
        let line = call_line(id, IconName::Goal, TITLE).copies(self.objective.clone());
        let action = match self.resolution.action {
            GoalAction::Resumed => "Resumed",
            GoalAction::Cleared => "Cleared",
            GoalAction::Unknown => return line,
        };
        let note = match self.resolution.wait_ms {
            None => action.to_string(),
            Some(ms) if ms < 1000 => format!("{action} immediately"),
            Some(ms) if ms < 60_000 => format!("{action} {}s later", ms / 1000),
            Some(ms) if ms < 3_600_000 => format!("{action} {}m later", ms / 60_000),
            Some(ms) => format!("{action} {}h later", ms / 3_600_000),
        };
        line.accessibility_label(format!("{TITLE}. {note}")).set_apart(note)
    }

    pub(crate) fn details(&self, objective: impl IntoElement, window: &Window, cx: &App) -> look::Card {
        let usage = format!("When blocked · {}", self.usage.text());
        let details = v_flex()
            .gap(Space::XSmall)
            .child(div().typeset(Type::Body, window).child(objective))
            .child(div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(usage));
        look::transcript_card().child(details)
    }

    pub(super) fn draw(
        &self,
        seq: Seq,
        open: bool,
        shared: &Shared,
        find: &FindLook,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let key = &ItemKey::Event(seq, 0);
        let toggle = Toggle {
            seq,
            excerpt: false,
            background: None,
            key,
            fold: Fold::Output,
            open,
            shared,
            find,
            in_row: InRow::Own(0),
        };
        let line = self.line(toggle.line_id());
        let show = || {
            let part = find::Part::GoalBlocked;
            let marks = toggle.marks(part, &self.objective);
            let text = find::marked(self.objective.clone(), &marks, &[], None);
            let details = self.details(text, window, cx).id(key.element(&part.name()));
            Some(div().pt(Space::XSmall).child(details).into_any_element())
        };
        row().child(line::drawn(line, None, show, &toggle, window, cx)).into_any_element()
    }
}
