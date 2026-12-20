use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Div, ParentElement as _, Styled as _, px};
use look::{BadgeKind, ControlSize, Lined as _, RowSize, Space};

use super::choices::{Choice, EXTENDED, HIGHEST, OTHER, SIX, USUAL, View, grow};
use super::window::ModelLayout as Layout;

const fn option(level: usize, agent: &'static str, model: &'static str, effort: &'static str) -> Choice {
    Choice { level: Some(level), agent, model, effort }
}

// Each entry is in addition to the default on the seven-level scale.
const OTHERS: [Choice; 23] = [
    option(1, "Codex", "Sol Mini", "Low"),
    option(1, "Antigravity", "Flash", "Low"),
    option(1, "Codex", "Sol", "Low"),
    option(2, "Codex", "Sol Mini", "Medium"),
    option(2, "Antigravity", "Flash", "Medium"),
    option(2, "Claude Code", "Haiku", "Medium"),
    option(3, "Claude Code", "Sonnet", "High"),
    option(3, "Antigravity", "Gemini Pro", "Low"),
    option(3, "Codex", "Sol Mini", "High"),
    option(4, "Claude Code", "Sonnet", "Extra high"),
    option(4, "Antigravity", "Gemini Pro", "Medium"),
    option(4, "Codex", "Atlas", "Medium"),
    option(4, "Antigravity", "Orion", "Medium"),
    OTHER,
    option(5, "Antigravity", "Gemini Pro", "High"),
    option(5, "Codex", "Atlas", "High"),
    option(5, "Claude Code", "Sonnet", "Max"),
    option(6, "Antigravity", "Orion", "High"),
    option(6, "Codex", "Atlas", "Extra high"),
    option(6, "Codex", "Nova", "High"),
    option(7, "Codex", "Nova", "Extra high"),
    option(7, "Antigravity", "Orion", "Max"),
    option(7, "Codex", "Atlas", "Max"),
];

pub(super) fn others(default: Choice) -> impl Iterator<Item = Choice> {
    OTHERS.into_iter().filter(move |choice| choice.level == default.level)
}

pub(super) fn level_for(agent: &str, model: &str, effort: &str) -> Option<usize> {
    EXTENDED
        .into_iter()
        .chain(OTHERS)
        .find(|c| c.agent == agent && c.model == model && c.effort == effort)
        .and_then(|c| c.level)
}

impl View<'_> {
    pub(super) fn heading(&self) -> Div {
        h_flex().h(RowSize::Small.height(self.window)).px(Space::Small).gap(Space::Small)
    }

    fn combination(&self, choice: Choice, selected: bool) -> Div {
        let c = look::colors(self.cx);
        h_flex()
            .gap(Space::XSmall)
            .child(self.label(choice.model).when(selected, |v| v.text_color(c.current)))
            .child(self.detail(choice.effort).when(selected, |v| v.text_color(c.current)))
    }

    pub(super) fn split_scale(&self, layout: Layout) -> Div {
        let small = self.narrow_picker;
        let focused = if layout == Layout::BrowseSix {
            SIX
        } else if layout == Layout::OpenOpus {
            HIGHEST
        } else {
            USUAL
        };
        let current = Self::selected(layout);
        let defaults = v_flex()
            .w(px(if small { 52.0 } else { 212.0 }))
            .flex_none()
            .pr(Space::Small)
            .line_right(self.cx)
            .gap(Space::XSmall)
            .child(self.heading().when(!small, |r| r.child(self.detail("Level defaults"))))
            .children(EXTENDED.into_iter().enumerate().map(|(index, default)| {
                let focus = focused == default;
                look::list_row(("level", index), RowSize::Small)
                    .chosen(focus)
                    .child(self.number(index + 1, current.level == default.level))
                    .when(!small, |r| {
                        r.child(self.combination(default, false))
                            .child(grow())
                            .when(!focus, |v| v.child(self.detail(format!("+{}", others(default).count()))))
                            .when(focus, |v| {
                                v.child(self.icon(Glyph::ChevronRight).text_color(look::colors(self.cx).text_muted))
                            })
                    })
            }));
        h_flex().items_stretch().gap(Space::Small).child(defaults).child(self.level_choices(focused, layout))
    }

    fn level_choices(&self, default: Choice, layout: Layout) -> Div {
        let current = Self::selected(layout);
        let target = if current.level == default.level { current } else { default };
        let title = self
            .heading()
            .children(default.level.map(|n| self.detail(format!("Level {n}"))))
            .child(grow())
            .child(self.detail("Agent").w(px(84.0)))
            .child(h_flex().w(ControlSize::Small.height(self.window)));
        let items = std::iter::once(default).chain(others(default));
        v_flex().flex_1().gap(Space::XSmall).child(title).children(items.enumerate().map(|(i, item)| {
            let selected = item == target;
            look::list_row(("model", i), RowSize::Small)
                .chosen(selected)
                .child(self.combination(item, selected))
                .when(item == default, |r| r.child(look::badge(BadgeKind::Plain, "Default")))
                .child(grow())
                .child(self.detail(item.agent).w(px(84.0)))
                .child(h_flex().w(ControlSize::Small.height(self.window)).justify_center().when(item == current, |r| {
                    r.child(self.icon(Glyph::Check).text_color(look::colors(self.cx).current))
                }))
        }))
    }
}
