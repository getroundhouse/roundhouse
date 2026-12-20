use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, Div, IntoElement, ParentElement as _, ScrollHandle, Styled, div};
use look::{ButtonKind, ControlSize, Space, Type, Typeset as _};

use super::choices::{ACTIVE, AFTER_ONCE, COPY, Choice, View};
use super::window::ModelLayout;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueStudy {
    Single,
    Inline,
    Below,
    WrappedRest,
    Wrapped,
    Wide,
}

struct Entry {
    text: &'static str,
    choice: Choice,
    speed: Option<&'static str>,
    file: Option<&'static str>,
}

const PROMPTS: [Entry; 3] = [
    Entry { text: "Check the branch switch too.", choice: AFTER_ONCE, speed: None, file: None },
    Entry {
        text: "Add a regression test for a late reply after switching branches twice.",
        choice: Choice { level: Some(4), effort: "High", ..ACTIVE },
        speed: Some("Fast"),
        file: None,
    },
    Entry { text: "Update the guide.", choice: COPY, speed: None, file: Some("guide.md") },
];

impl View<'_> {
    pub(super) fn queue(&self, layout: ModelLayout) -> Option<AnyElement> {
        let ModelLayout::Queued(study) = layout else { return None };
        let entries = if study == QueueStudy::Single { &PROMPTS[..1] } else { &PROMPTS[..] };
        let rows = entries.iter().enumerate().map(|(index, entry)| {
            let hovered = index == 1 && study != QueueStudy::WrappedRest;
            let wrap = index == 1 && matches!(study, QueueStudy::Wrapped | QueueStudy::WrappedRest);
            self.entry(entry, hovered, wrap, study).into_any_element()
        });
        let queue = crate::queued_prompts(rows, false, &ScrollHandle::new(), self.window, self.cx);
        crate::composer_tray(vec![queue], self.window, self.cx)
    }

    fn entry(&self, entry: &Entry, hovered: bool, wrap: bool, study: QueueStudy) -> Div {
        let colors = look::colors(self.cx);
        let prompt = h_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::Small)
            .typeset(Type::Body, self.window)
            .child(div().min_w_0().truncate().child(entry.text))
            .when_some(entry.file, |line, file| {
                line.child(
                    h_flex()
                        .gap(Space::XSmall)
                        .flex_none()
                        .text_color(colors.text_muted)
                        .child(self.icon(IconName::File))
                        .child(file),
                )
            });
        let selection = h_flex()
            .flex_none()
            .gap(Space::Small)
            .children(entry.choice.level.map(|level| self.number(level, false)))
            .child(self.detail(entry.choice.title()))
            .when_some(entry.speed, |row, speed| row.child(self.detail("·")).child(self.detail(speed)));
        let row = crate::queued_prompt_row().when(hovered, |r| r.bg(colors.inset));
        let line = h_flex().w_full().gap(Space::Small).min_h(ControlSize::Small.height(self.window)).child(prompt);
        let stacked = v_flex().min_w_0().flex_1().gap(Space::XSmall);
        let actions = || queue_actions(entry.choice == ACTIVE && entry.speed.is_none());
        if wrap {
            let details =
                h_flex().w_full().justify_between().child(actions().when(!hovered, Styled::invisible)).child(selection);
            row.child(stacked.child(line).child(details))
        } else if study == QueueStudy::Below {
            row.child(stacked.child(line.when(hovered, |v| v.child(actions()))).child(selection))
        } else {
            row.child(line.min_w_0().flex_1()).when(hovered, |v| v.child(actions())).child(selection)
        }
    }
}

fn queue_actions(can_steer: bool) -> Div {
    let button =
        |name: &'static str, icon| look::icon_button(name, ButtonKind::Quiet, ControlSize::Small, icon).tooltip(name);
    h_flex()
        .flex_none()
        .gap(Space::XSmall)
        .child(button("Edit", IconName::Pencil))
        .child(button("Remove", IconName::Trash))
        .child(button("Steer", IconName::ArrowUp).off(!can_steer))
}
