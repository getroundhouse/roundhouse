use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{Anchor, App, Div, ParentElement as _, SharedString, Styled as _, Window, div, px};
use look::{
    ButtonKind, ControlSize, Corner, IconSize, IconSizing as _, Shaped as _, Space, Strength, Type, Typeset as _,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Choice {
    pub level: Option<usize>,
    pub model: &'static str,
    pub effort: &'static str,
    pub agent: &'static str,
}

const fn claude(level: Option<usize>, model: &'static str, effort: &'static str) -> Choice {
    Choice { level, model, effort, agent: "Claude Code" }
}

const fn sol(level: usize, effort: &'static str) -> Choice {
    Choice { level: Some(level), model: "Sol", effort, agent: "Codex" }
}

pub(super) const LIGHT: Choice = claude(Some(1), "Haiku", "Low");
pub(super) const EDIT: Choice = claude(Some(2), "Sonnet", "Medium");
pub(super) const BUILD: Choice = sol(3, "Medium");
pub(super) const USUAL: Choice = sol(4, "High");
pub(super) const OTHER: Choice = claude(Some(4), "Opus", "High");
pub(super) const TOP: Choice = claude(Some(5), "Opus", "Max");
pub(super) const ACTIVE: Choice = Choice { level: Some(5), model: "Astra", effort: "Extra high", agent: "Codex" };
pub(super) const AFTER_ONCE: Choice = claude(Some(3), "Opus", "High");
pub(super) const START: Choice = claude(Some(4), "Opus", "Extra high");
pub(super) const COPY: Choice = claude(None, "Sonnet", "Low");
pub(super) const HIGHEST: Choice = claude(Some(7), "Opus", "Max");
pub(super) const SIX: Choice = claude(Some(6), "Opus", "Extra high");
pub(super) const SCALE: [Choice; 5] = [LIGHT, EDIT, BUILD, USUAL, TOP];

pub(super) const EXTENDED: [Choice; 7] = [LIGHT, EDIT, BUILD, USUAL, sol(5, "Extra high"), SIX, HIGHEST];

impl Choice {
    pub(super) fn title(self) -> String {
        format!("{} {}", self.model, self.effort)
    }
}

pub(super) struct View<'a> {
    pub window: &'a Window,
    pub cx: &'a App,
    pub narrow_picker: bool,
}

pub(super) fn grow() -> Div {
    div().flex_1().min_w_0()
}

pub(super) fn pick(id: &'static str, title: impl Into<SharedString>) -> look::MenuButton {
    look::button(id, ButtonKind::Borderless, ControlSize::Small, title).menu(Anchor::TopLeft, |m, _, _| m)
}

pub(super) fn select(id: &'static str, label: &'static str, width: f32) -> look::MenuButton {
    look::button(id, ButtonKind::Outlined, ControlSize::Regular, label)
        .width(px(width))
        .menu(Anchor::TopLeft, |m, _, _| m)
}

pub(super) fn small(id: &'static str, label: &'static str) -> look::Button {
    look::button(id, ButtonKind::Quiet, ControlSize::Small, label)
}

pub(super) fn action(id: &'static str, icon: Glyph) -> look::Button {
    look::icon_button(id, ButtonKind::Quiet, ControlSize::Small, icon)
}

impl View<'_> {
    pub(super) fn icon(&self, icon: Glyph) -> Icon {
        Icon::new(icon).sized(IconSize::Regular, self.window)
    }

    pub(super) fn detail(&self, words: impl Into<SharedString>) -> Div {
        div().typeset(Type::Detail, self.window).text_color(look::colors(self.cx).text_muted).child(words.into())
    }

    pub(super) fn label(&self, words: impl Into<SharedString>) -> Div {
        div().typeset(Type::Body, self.window).emphasis().child(words.into())
    }

    pub(super) fn number(&self, value: usize, selected: bool) -> Div {
        let c = look::colors(self.cx);
        h_flex()
            .flex_none()
            .justify_center()
            .size(ControlSize::Small.height(self.window))
            .corners(Corner::Control)
            .bg(if selected { c.brand } else { Strength::XSoft.of(c.text) })
            .text_color(if selected { c.on_main } else { c.text_muted })
            .typeset(Type::Detail, self.window)
            .emphasis()
            .child(value.to_string())
    }

    pub(super) fn panel(&self) -> Div {
        let c = look::colors(self.cx);
        v_flex().w_full().bg(c.inset).border(look::EDGE).border_color(c.edge).corners(Corner::Card)
    }

    pub(super) fn identity(&self, choice: Choice, active: bool) -> Div {
        h_flex()
            .gap(Space::Small)
            .children(choice.level.map(|n| self.number(n, active)))
            .child(self.label(choice.title()))
    }
}
