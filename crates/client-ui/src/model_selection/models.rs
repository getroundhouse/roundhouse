use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{ButtonKind, ControlSize, Lined as _, RowSize, Side, Space, SwitchKind, Type, Typeset as _};
use protocol::capability::settings::{ModelOffer, Speed};
use protocol::prompt::ModelSelection;

use super::choices::{model_tip, speed_name};
use super::picker::{Column, detail, grow, heading, number};
use super::search::Match;
use super::{EmptyControl, Picker};

pub(super) fn speeds(offer: &ModelOffer) -> Vec<Speed> {
    let mut values = vec![Speed::Standard];
    for speed in &offer.speeds {
        if speed.id().is_some() && !values.contains(speed) {
            values.push(speed.clone());
        }
    }
    values
}

impl Picker {
    pub(super) fn models(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let matches = self.choices.search(&self.query, self.filter);
        let count = matches.len();
        let unit = match (self.query.is_empty(), count) {
            (true, 1) => "model",
            (true, _) => "models",
            (false, 1) => "match",
            (false, _) => "matches",
        };
        let head = heading(window)
            .child(detail(format!("{count} {unit}"), window, cx))
            .child(grow())
            .child(self.agent_filter(cx));
        if matches.is_empty() {
            return v_flex().child(head).child(self.empty(window, cx));
        }
        let rows = matches.iter().enumerate().map(|(index, m)| self.match_row(m, index, window, cx));
        let list = v_flex()
            .id("model-results")
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .gap(Space::XSmall)
            .children(rows);
        let left =
            v_flex().min_w_0().flex_1().pr(Space::Small).line_right(cx).gap(Space::XSmall).child(head).child(list);
        let preview = self.preview.as_ref();
        let selected = preview.and_then(|p| matches.iter().find(|m| m.matches(p)).map(|m| (p, m.offer)));
        let options = selected.map(|(p, offer)| self.options(p, offer, window, cx));
        h_flex().items_stretch().gap(Space::Small).child(left).children(options)
    }

    fn agent_filter(&self, cx: &Context<Self>) -> Div {
        let this = cx.weak_entity();
        let filter = self.filter;
        let name = filter.and_then(|kind| self.choices.source(kind)).map_or("All agents", |s| &s.name).to_owned();
        let agents: Vec<_> =
            self.choices.agents.iter().map(|s| (Some(s.kind), s.name.clone(), s.unavailable.clone())).collect();
        let button = look::button("filter-agents", ButtonKind::Borderless, ControlSize::Small, name)
            .stands_out(&[Side::Left])
            .menu(Anchor::TopLeft, move |mut menu, _, _| {
                for (kind, name, reason) in
                    std::iter::once((None, "All agents".to_string(), None)).chain(agents.iter().cloned())
                {
                    let this = this.clone();
                    let row = look::menu_row(name)
                        .chosen(kind == filter)
                        .when_some(reason, look::MenuRow::tooltip)
                        .on_choose(move |w, cx| {
                            let _ = this.update(cx, |t, cx| {
                                t.browse_levels = false;
                                t.filter = kind;
                                t.column = Column::Models;
                                t.reset();
                                t.focus(w, cx);
                                cx.notify();
                            });
                        });
                    menu = menu.row(row);
                }
                menu
            });
        h_flex().w(px(if self.narrow() { 90.0 } else { 108.0 })).child(button)
    }

    fn match_row(&self, m: &Match<'_>, index: usize, window: &Window, cx: &Context<Self>) -> look::ListRow {
        let chosen = self.preview.as_ref().is_some_and(|p| m.matches(p));
        let name = m.offer.label_for(m.model);
        let label = div()
            .min_w_0()
            .typeset(Type::Body, window)
            .emphasis()
            .truncate()
            .when(chosen, |v| v.text_color(look::colors(cx).current))
            .child(name.clone());

        let current = self.choices.current.as_ref().is_some_and(|p| m.matches(p));
        let mut row = look::list_row(("model-match", index), RowSize::Small)
            .chosen(chosen)
            .listed(name)
            .child(grow().overflow_hidden().child(label));
        if self.filter.is_none() {
            row = row.child(
                detail(m.source.name.clone(), window, cx)
                    .flex_none()
                    .w(px(if self.narrow() { 90.0 } else { 108.0 }))
                    .truncate(),
            );
        }
        let note = self.switching.as_deref().filter(|_| !current);
        let tip = model_tip(m.model, m.models, &m.source.name, note);
        let agent = m.source.kind;
        let model = m.model.clone();
        row.when_some(tip, look::ListRow::tooltip).on_click(cx.listener(move |t, _, w, cx| {
            if !chosen {
                t.preview = t
                    .choices
                    .search(&t.query, Some(agent))
                    .into_iter()
                    .find(|row| *row.model == model)
                    .map(|row| row.preview(&t.choices));
                t.reveal_effort();
            }
            t.column = Column::Models;
            t.focus(w, cx);
            cx.notify();
        }))
    }

    fn status_empty(
        reason: String,
        retry: Option<protocol::model::ModelListKey>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(Space::Medium)
            .child(
                detail(reason.clone(), window, cx)
                    .id("agent-model-status")
                    .test_support()
                    .aria_label(reason)
                    .max_w_full()
                    .truncate(),
            )
            .when_some(retry, |v, key| {
                v.child(
                    look::button("retry-agent-models", ButtonKind::Edged, ControlSize::Small, "Retry").on_click(
                        cx.listener(move |t, _, w, cx| (t.finish)(super::Decision::Retry(key.clone()), w, cx)),
                    ),
                )
            })
    }

    fn empty(&self, window: &Window, cx: &Context<Self>) -> Div {
        if self.query.is_empty() {
            let reason = match self.choices.empty_state() {
                EmptyControl::Loading => Some("Loading models…"),
                EmptyControl::NoAgents => Some("No agents configured. Connect an account in Settings."),
                EmptyControl::Choose => None,
            };
            if let Some(reason) = reason {
                return Self::status_empty(reason.to_owned(), None, window, cx);
            }
        }
        let single = (self.filter.is_none() && self.query.is_empty() && self.choices.agents.len() == 1)
            .then(|| self.choices.agents.first())
            .flatten();
        if let Some(source) = self.filter.and_then(|kind| self.choices.source(kind)).or(single)
            && let Some(reason) = &source.unavailable
        {
            return Self::status_empty(reason.clone(), source.retry.clone(), window, cx);
        }
        let location =
            self.filter.and_then(|a| self.choices.source(a)).map_or(String::new(), |s| format!(" in {}", s.name));
        let title = if self.query.is_empty() {
            format!("No models available{location}")
        } else {
            format!("No matches for “{}”{location}", self.query)
        };
        let retry = if self.filter.is_some() && !self.choices.search(&self.query, None).is_empty() {
            Some(("Show matches across all agents", true))
        } else {
            (!self.query.is_empty()).then_some(("Clear search", false))
        };
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(Space::Medium)
            .child(div().max_w_full().truncate().typeset(Type::Body, window).emphasis().child(title))
            .when_some(retry, |v, (label, all)| {
                v.child(look::button("retry-model-search", ButtonKind::Edged, ControlSize::Small, label).on_click(
                    cx.listener(move |t, _, w, cx| {
                        if all {
                            t.filter = None;
                            t.reset();
                            t.focus(w, cx);
                            cx.notify();
                        } else {
                            t.escape(w, cx);
                        }
                    }),
                ))
            })
    }

    fn options(&self, selection: &ModelSelection, offer: &ModelOffer, window: &Window, cx: &Context<Self>) -> Div {
        let mut ranked = false;
        let rows = offer.efforts.iter().enumerate().filter_map(|(index, e)| {
            let label = e.label()?.to_owned();
            e.id().as_str()?;
            let chosen = e.id() == &selection.effort;
            let next = ModelSelection { effort: e.id().clone(), ..selection.clone() };
            let level_index = self.choices.level_index(&next);
            ranked |= level_index.is_some();
            Some(
                look::list_row(("model-effort", index), RowSize::Small)
                    .listed(label.clone())
                    .chosen(chosen)
                    .child(
                        grow()
                            .typeset(Type::Body, window)
                            .emphasis()
                            .truncate()
                            .when(chosen, |v| v.text_color(look::colors(cx).current))
                            .child(label),
                    )
                    .children(level_index.map(|n| number(n + 1, chosen, window, cx)))
                    .on_click(cx.listener(move |t, _, w, cx| {
                        t.preview = Some(next.clone());
                        t.focus(w, cx);
                        cx.notify();
                    })),
            )
        });
        let efforts = v_flex()
            .id("effort-list")
            .gap(Space::XSmall)
            .overflow_y_scroll()
            .track_scroll(&self.effort_scroll)
            .children(rows);
        let title = heading(window)
            .child(detail("Effort", window, cx))
            .child(grow())
            .when(ranked, |v| v.child(detail("Level", window, cx)));

        let pane = v_flex()
            .w(px(if self.narrow() { 150.0 } else { 208.0 }))
            .flex_none()
            .gap(Space::XSmall)
            .when(!offer.efforts.is_empty(), |v| v.child(title).child(efforts));
        if self.assignment.is_some() {
            return pane;
        }
        let speeds = self.speed_control(selection, offer, window, cx);
        pane.child(grow()).child(
            v_flex()
                .flex_none()
                .pt(Space::XSmall)
                .gap(Space::XSmall)
                .child(detail("Speed", window, cx).pl(Space::Small))
                .child(speeds),
        )
    }

    fn speed_control(
        &self,
        selection: &ModelSelection,
        offer: &ModelOffer,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let values = speeds(offer);
        if values.len() == 1 {
            return heading(window).child(detail("Standard only", window, cx)).into_any_element();
        }
        let choices: Vec<_> = values
            .into_iter()
            .map(|speed| {
                let name = speed_name(&speed, Some(offer));
                let chosen = speed == selection.speed;
                let next = ModelSelection { speed, ..selection.clone() };
                let this = cx.weak_entity();
                let change = move |w: &mut Window, cx: &mut gpui_kit::App| {
                    let _ = this.update(cx, |t, cx| {
                        t.preview = Some(next.clone());
                        t.focus(w, cx);
                        cx.notify();
                    });
                };
                (name, chosen, change)
            })
            .collect();
        if choices.len() > 3 || self.narrow() && choices.len() > 2 || choices.iter().any(|(name, _, _)| name.len() > 10)
        {
            let name = speed_name(&selection.speed, Some(offer));
            return h_flex()
                .child(look::button("model-speeds", ButtonKind::Borderless, ControlSize::Small, name).menu(
                    Anchor::TopLeft,
                    move |mut menu, _, _| {
                        for (name, chosen, pick) in choices.clone() {
                            menu = menu.row(look::menu_row(name).chosen(chosen).on_choose(pick));
                        }
                        menu
                    },
                ))
                .into_any_element();
        }
        let mut control = look::switch(SwitchKind::Tracked);
        for (index, (name, chosen, pick)) in choices.into_iter().enumerate() {
            control = control.words(("model-speed", index), name, chosen, pick);
        }
        h_flex().child(control).into_any_element()
    }
}
