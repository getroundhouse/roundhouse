use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Div, InteractiveElement as _, ParentElement as _, ScrollHandle, StatefulInteractiveElement as _,
    Styled as _, Window, px,
};
use look::{BadgeKind, ControlSize, IconSize, IconSizing as _, Lined as _, RowSize, Space, Type, Typeset as _};
use protocol::levels::ModelChoice;

use super::Picker;
use super::choices::{effort_name, model_name};
use super::picker::{check, detail, grow, heading, number};

impl Picker {
    pub(super) fn scale(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let list = LevelList {
            narrow: self.narrow(),
            browsing: self.level + 1,
            current: self.choices.current.as_ref().and_then(|s| self.choices.position(s)).map(|i| i + 1),
        };
        let levels = self.choices.levels();
        let defaults = levels.iter().enumerate().filter_map(|(index, level)| {
            let first = self.entry(level.choices.first()?);
            let row = list.default_row(index + 1, &first, level.choices.len() - 1, window, cx);
            Some(row.on_click(cx.listener(move |t, _, w, cx| {
                t.level = index;
                t.reset();
                t.focus(w, cx);
                cx.notify();
            })))
        });
        let alternatives = levels.get(self.level).into_iter().flat_map(|l| {
            l.choices.iter().enumerate().map(|(i, c)| self.choice_row(c, i, l.choices.len(), window, cx))
        });
        list.draw(defaults, alternatives, &self.scroll, window, cx)
    }

    fn entry(&self, choice: &ModelChoice) -> LevelEntry {
        let source = self.choices.source(choice.agent);
        let offer = self.choices.models(choice.agent).and_then(|m| m.offer(&choice.model));
        LevelEntry {
            model: model_name(&choice.model, offer),
            effort: effort_name(&choice.effort, offer),
            agent: source.map_or(choice.agent.as_str(), |s| &s.name).to_owned(),
        }
    }

    fn choice_row(
        &self,
        choice: &ModelChoice,
        i: usize,
        count: usize,
        window: &Window,
        cx: &Context<Self>,
    ) -> look::ListRow {
        let selected = self.preview.as_ref().is_some_and(|p| choice.matches(p));
        let current = self.choices.current.as_ref().is_some_and(|p| choice.matches(p));
        let mut row = self.entry(choice).row(i, count, selected, current, window, cx);
        if let Some(pick) = self.choices.alternative(self.level, choice) {
            if !current && let Some(note) = &self.switching {
                row = row.tooltip(note.clone());
            }
            row.on_click(cx.listener(move |t, _, w, cx| {
                t.preview = Some(pick.selection.clone());
                t.apply(w, cx);
            }))
        } else {
            let source = self.choices.source(choice.agent);
            row.off(true).tooltip(
                source.and_then(|s| s.unavailable.clone()).unwrap_or_else(|| "Unavailable for this workspace".into()),
            )
        }
    }
}

pub(crate) struct LevelList {
    pub narrow: bool,
    pub browsing: usize,
    pub current: Option<usize>,
}

impl LevelList {
    pub(crate) fn draw(
        &self,
        defaults: impl IntoIterator<Item = look::ListRow>,
        alternatives: impl IntoIterator<Item = look::ListRow>,
        scroll: &ScrollHandle,
        window: &Window,
        cx: &App,
    ) -> Div {
        let defaults = v_flex()
            .w(px(if self.narrow { 52.0 } else { 212.0 }))
            .flex_none()
            .pr(Space::Small)
            .line_right(cx)
            .gap(Space::XSmall)
            .child(heading(window).when(!self.narrow, |v| v.child(detail("Level defaults", window, cx))))
            .children(defaults);
        let right = v_flex().flex_1().min_w_0().gap(Space::XSmall).child(
            heading(window)
                .child(detail(format!("Level {}", self.browsing), window, cx))
                .child(grow())
                .child(detail("Agent", window, cx).w(px(84.0)))
                .child(h_flex().w(ControlSize::Small.height(window))),
        );
        let alternatives = v_flex()
            .id("level-choices")
            .overflow_y_scroll()
            .track_scroll(scroll)
            .gap(Space::XSmall)
            .children(alternatives);
        h_flex().items_stretch().gap(Space::Small).child(defaults).child(right.child(alternatives))
    }

    pub(crate) fn default_row(
        &self,
        level: usize,
        first: &LevelEntry,
        extra: usize,
        window: &Window,
        cx: &App,
    ) -> look::ListRow {
        let selected = self.browsing == level;
        let row = look::list_row(("browse-level", level), RowSize::Small)
            .listed(format!("Level {level}"))
            .chosen(selected)
            .child(number(level, self.current == Some(level), window, cx));
        if self.narrow {
            return row;
        }
        row.child(first.combination(false, window, cx))
            .when(!selected && extra > 0, |v| v.child(detail(format!("+{extra}"), window, cx)))
            .when(selected, |v| {
                v.child(
                    Icon::new(IconName::ChevronRight)
                        .sized(IconSize::Regular, window)
                        .text_color(look::colors(cx).text_muted),
                )
            })
    }
}

pub(crate) struct LevelEntry {
    pub model: String,
    pub effort: Option<String>,
    pub agent: String,
}

impl LevelEntry {
    fn combination(&self, selected: bool, window: &Window, cx: &App) -> Div {
        let color = look::colors(cx).current;
        h_flex()
            .min_w_0()
            .flex_1()
            .gap(Space::XSmall)
            .child(
                gpui_kit::div()
                    .min_w_0()
                    .typeset(Type::Body, window)
                    .emphasis()
                    .truncate()
                    .when(selected, |v| v.text_color(color))
                    .child(self.model.clone()),
            )
            .children(
                self.effort.clone().map(|e| detail(e, window, cx).flex_none().when(selected, |v| v.text_color(color))),
            )
    }

    pub(crate) fn row(
        self,
        i: usize,
        count: usize,
        selected: bool,
        current: bool,
        window: &Window,
        cx: &App,
    ) -> look::ListRow {
        let effort = self.effort.as_deref().unwrap_or_default();
        look::list_row(("level-choice", i), RowSize::Small)
            .listed(format!("{} {effort} · {}", self.model, self.agent))
            .chosen(selected)
            .child(self.combination(selected, window, cx))
            .when(i == 0 && count > 1, |r| r.child(look::badge(BadgeKind::Plain, "Default")))
            .child(detail(self.agent, window, cx).w(px(84.0)).truncate().flex_none())
            .child(
                h_flex()
                    .flex_none()
                    .w(ControlSize::Small.height(window))
                    .justify_center()
                    .when(current, |v| v.child(check(window, cx))),
            )
    }
}
