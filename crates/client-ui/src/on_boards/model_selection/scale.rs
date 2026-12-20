use gpui_kit::component::h_flex;
use gpui_kit::{Div, ScrollHandle, Styled as _};
use look::{RowSize, Space};

use super::choices::{Choice, EXTENDED, HIGHEST, OTHER, SIX, USUAL, View};
use super::window::ModelLayout as Layout;
use crate::model_selection::{Availability, LevelEntry, LevelList};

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

pub(super) fn others(default: Choice) -> impl Iterator<Item = Choice> + Clone {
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

    pub(super) fn split_scale(&self, layout: Layout) -> Div {
        let focused = if layout == Layout::BrowseSix {
            SIX
        } else if layout == Layout::OpenOpus {
            HIGHEST
        } else {
            USUAL
        };
        let current = Self::selected(layout);
        let list =
            LevelList { narrow: self.narrow_picker, browsing: focused.level.unwrap_or(1), current: current.level };
        let entry = |choice: Choice| LevelEntry {
            model: choice.model.to_owned(),
            follows_agent: false,
            effort: Some(choice.effort.to_owned()),
            agent: choice.agent.to_owned(),
        };
        let defaults = EXTENDED.into_iter().enumerate().map(|(i, default)| {
            list.default_row(i + 1, &entry(default), others(default).count(), self.window, self.cx)
        });
        let target = if current.level == focused.level { current } else { focused };
        let items = std::iter::once(focused).chain(others(focused));
        let scroll = ScrollHandle::new();
        if let Some(index) = items.clone().position(|item| item == target) {
            scroll.scroll_to_item(index);
        }
        let alternatives = items.enumerate().map(|(i, item)| {
            entry(item).row(i, Availability::Available, item == target, item == current, self.window, self.cx)
        });
        list.draw(defaults, alternatives, &scroll, self.window, self.cx)
    }
}
