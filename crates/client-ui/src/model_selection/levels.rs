use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Div, InteractiveElement as _, ParentElement as _, ScrollHandle, StatefulInteractiveElement as _,
    Styled as _, Window, div, px, relative,
};
use look::{BadgeKind, ControlSize, Lined as _, RowSize, Space, Type, Typeset as _};
use protocol::model_scale::ModelChoice;

use super::Picker;
use super::choices::{effort_name, model_tip};
use super::picker::{check, detail, heading, number};

impl Picker {
    pub(super) fn scale(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let list = LevelList {
            narrow: self.narrow(),
            browsing: self.level_index + 1,
            current: self.choices.current.as_ref().and_then(|s| self.choices.level_index(s)).map(|i| i + 1),
        };
        let defaults = self.choices.levels().iter().enumerate().filter_map(|(index, _)| {
            let visible = self.choices.level_choices(index);
            let (first, tip) = self.entry(visible.first()?, None);
            let row = list.default_row(index + 1, &first, visible.len() - 1, window, cx);
            Some(row.when_some(tip, look::ListRow::tooltip).on_click(cx.listener(move |t, _, w, cx| {
                t.level_index = index;
                t.reset();
                t.focus(w, cx);
                cx.notify();
            })))
        });
        let alternatives = self
            .choices
            .level_choices(self.level_index)
            .into_iter()
            .enumerate()
            .map(|(i, choice)| self.choice_row(choice, i, window, cx));
        list.draw(defaults, alternatives, &self.scroll, window, cx)
    }

    fn entry(&self, choice: &ModelChoice, note: Option<&str>) -> (LevelEntry, Option<String>) {
        let source = self.choices.source(choice.agent);
        let models = self.choices.models(choice.agent);
        let entry = LevelEntry {
            model: crate::model_label(&choice.model, models),
            effort: effort_name(&choice.effort, models.and_then(|m| m.offer(&choice.model))),
            agent: source.map_or(choice.agent.as_str(), |s| &s.name).to_owned(),
        };
        let tip = models.and_then(|m| model_tip(&choice.model, m, &entry.agent, note));
        (entry, tip)
    }

    fn choice_row(&self, choice: &ModelChoice, i: usize, window: &Window, cx: &Context<Self>) -> look::ListRow {
        let preview = self.preview.as_ref().is_some_and(|p| choice.matches(p));
        let current = self.choices.current.as_ref().is_some_and(|p| choice.matches(p));
        let pick = self.choices.alternative(self.level_index, choice);
        let availability = match &pick {
            None => Availability::Unavailable,
            Some(pick) if i > 0 && pick.level_id.is_some() => Availability::FirstAvailable,
            Some(_) => Availability::Available,
        };
        let note = self.switching.as_deref().filter(|_| !current);
        let (entry, tip) = self.entry(choice, note);
        let row = entry.row(i, availability, preview, current, window, cx);
        if let Some(pick) = pick {
            let row = row.when_some(tip, look::ListRow::tooltip);
            row.on_click(cx.listener(move |t, _, w, cx| {
                t.preview = Some(pick.selection.clone());
                t.apply(w, cx);
            }))
        } else {
            let source = self.choices.source(choice.agent);
            row.tooltip(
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
            .w(px(if self.narrow { 52.0 } else { 332.0 }))
            .max_w(relative(0.54))
            .flex_none()
            .pr(Space::Small)
            .line_right(cx)
            .gap(Space::XSmall)
            .child(heading(window).when(!self.narrow, |v| {
                v.child(detail("Level defaults", window, cx).flex_1())
                    .child(default_effort("Effort", window, cx))
                    .child(count_slot())
            }))
            .children(defaults);
        let title = format!("Level {} · In order of preference", self.browsing);
        let alternatives = v_flex()
            .id("level-choices")
            .overflow_y_scroll()
            .track_scroll(scroll)
            .gap(Space::XSmall)
            .children(alternatives);
        let right = v_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::XSmall)
            .child(heading(window).child(detail(title, window, cx)))
            .child(alternatives);
        h_flex().items_stretch().gap(Space::Small).child(defaults).child(right)
    }

    pub(crate) fn default_row(
        &self,
        level_number: usize,
        first: &LevelEntry,
        extra: usize,
        window: &Window,
        cx: &App,
    ) -> look::ListRow {
        let row = look::list_row(("browse-level", level_number), RowSize::Regular)
            .listed(format!("Level {level_number}"))
            .chosen(self.browsing == level_number)
            .child(number(level_number, self.current == Some(level_number), window, cx));
        if self.narrow {
            return row;
        }
        row.child(first.name(window))
            .child(default_effort(first.effort.as_deref().unwrap_or_default(), window, cx))
            .child(count_slot().when(extra > 0, |v| v.child(detail(format!("+{extra}"), window, cx))))
    }
}

fn default_effort(text: &str, window: &Window, cx: &App) -> Div {
    detail(text.to_owned(), window, cx).w(px(76.0)).flex_none().truncate()
}

fn count_slot() -> Div {
    h_flex().w(px(16.0)).flex_none().justify_center()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Availability {
    Available,
    FirstAvailable,
    Unavailable,
}

pub(crate) struct LevelEntry {
    pub model: String,
    pub effort: Option<String>,
    pub agent: String,
}

impl LevelEntry {
    fn name(&self, window: &Window) -> Div {
        div()
            .min_w_0()
            .flex_1()
            .typeset(Type::Body, window)
            .emphasis()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis_middle()
            .child(self.model.clone())
    }

    pub(crate) fn row(
        self,
        i: usize,
        availability: Availability,
        preview: bool,
        current: bool,
        window: &Window,
        cx: &App,
    ) -> look::ListRow {
        let color = look::colors(cx).current;
        let unavailable = availability == Availability::Unavailable;
        let effort = self.effort.as_deref().unwrap_or_default();
        let mut label = format!("{} {effort} · {}", self.model, self.agent);
        let mut description = h_flex().gap_x(Space::Small).flex_wrap().child(detail(self.agent.clone(), window, cx));
        if unavailable {
            label.push_str(" · Unavailable");
            description = description.child(detail("· Unavailable", window, cx));
        }
        if availability == Availability::FirstAvailable {
            label.push_str(" · First available");
            description = description.child(look::badge(BadgeKind::Plain, "First available"));
        }
        let title = h_flex()
            .min_w_0()
            .gap(Space::Small)
            .when(unavailable, |v| v.text_color(look::colors(cx).text_muted))
            .child(self.name(window).when(preview, |v| v.text_color(color)))
            .child(
                detail(effort.to_owned(), window, cx)
                    .w(px(65.0))
                    .flex_none()
                    .truncate()
                    .when(preview, |v| v.text_color(color)),
            );
        look::list_row(("level-choice", i), RowSize::Regular)
            .listed(label)
            .wraps()
            .chosen(preview)
            .off(unavailable)
            .child(v_flex().flex_1().min_w_0().child(title).child(description))
            .child(
                h_flex()
                    .flex_none()
                    .size(ControlSize::Small.height(window))
                    .justify_center()
                    .when(current, |v| v.child(check(window, cx))),
            )
    }
}
