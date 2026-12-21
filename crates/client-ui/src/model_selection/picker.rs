use std::rc::Rc;

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::input::{InputEvent, InputState, MoveDown, MoveLeft, MoveRight, MoveUp};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, ScrollHandle, Styled as _, Subscription, Window, div, px,
};
use look::{
    ButtonKind, ControlSize, Corner, IconSize, IconSizing as _, InRegion as _, KeyKind, Lined as _, RowSize,
    Shaped as _, Space, Strength, SwitchKind, Type, Typeset as _,
};
use protocol::model::AgentKind;
use protocol::prompt::ModelSelection;

use super::navigation::{LeavePicker, NextOption, PreviousOption};
use super::{Choices, Pick, Target};

pub enum Decision {
    Apply(Pick),
    Cancel,
    Manage(Option<protocol::model_scale::ScaleLevelId>),
    Retry(protocol::model::ModelListKey),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Column {
    Models,
    Effort,
    Speed,
}

type Finish = Rc<dyn Fn(Decision, &mut Window, &mut App)>;

pub struct Picker {
    pub(super) choices: Choices,
    pub(super) target: Target,
    pub(super) switching: Option<String>,
    pub(super) filter: Option<AgentKind>,
    pub(super) query: String,
    pub(super) browse_levels: bool,
    pub(super) column: Column,
    pub(super) level_index: usize,
    pub(super) preview: Option<ModelSelection>,
    pub(super) scroll: ScrollHandle,
    pub(super) effort_scroll: ScrollHandle,
    pub(super) width: Pixels,
    pub(super) assignment: Option<super::settings::Assignment>,
    input: Entity<InputState>,
    _changes: Subscription,
    pub(super) finish: Finish,
}

impl Picker {
    pub(crate) const WIDTH: f32 = 648.0;

    // Keep the search field still when switching tabs. Allow four two-line choices or the entire scale.
    pub(crate) fn body_height(levels: usize, window: &Window) -> Pixels {
        let gap = Space::XSmall.size();
        let heading = RowSize::Small.height(window);
        let choice = Type::Body.default_lines(window) + Type::Detail.default_lines(window) + Space::Small.size() * 2.0;
        let defaults = (0..levels).fold(heading, |h, _| h + RowSize::Regular.height(window) + gap);
        defaults.max(heading + (choice.round() + gap) * 4.0)
    }

    pub fn new(
        choices: Choices,
        target: Target,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
        finish: impl Fn(Decision, &mut Window, &mut App) + 'static,
    ) -> Self {
        let hint =
            if width < px(584.0) { "Search models, agents, efforts" } else { "Search models, agents and efforts" };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let changes = cx.subscribe_in(&input, window, |this, input, event, window, cx| match event {
            InputEvent::Change => this.search(input.read(cx).value().to_string(), cx),
            InputEvent::PressEnter { .. } => this.apply(window, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        });
        let current_index = choices.current.as_ref().and_then(|s| choices.level_index(s));
        let mut picker = Self {
            level_index: current_index.unwrap_or(0),
            target,
            input,
            assignment: None,
            choices,
            width,
            switching: None,
            _changes: changes,
            preview: None,
            query: String::new(),
            browse_levels: current_index.is_some(),
            column: Column::Models,
            filter: None,
            scroll: ScrollHandle::new(),
            effort_scroll: ScrollHandle::new(),
            finish: Rc::new(finish),
        };
        picker.reset();
        picker
    }

    /// Add to the composer's surface so the panel lines up with the whole draft, regardless of
    /// how much space the level track takes beside the model button.
    pub fn popup(picker: &Entity<Self>, cx: &App) -> Div {
        let open = picker.read(cx);
        let focus = open.input.focus_handle(cx);
        let finish = open.finish.clone();
        let content = picker.clone();
        let (corner, anchor) = match open.target {
            Target::Chat => (div().absolute().top_0().left_0(), gpui_kit::Anchor::BottomLeft),
            Target::Workspace => (div().absolute().bottom_0().left_0(), gpui_kit::Anchor::TopLeft),
        };
        let panel = gpui_kit::base::Popover::new("model-options")
            .trigger_with(|_, _, _| div().into_any_element())
            .anchor(anchor)
            .offset(Space::XSmall.size())
            .open(true)
            .track_focus(&focus)
            .on_open_change(move |active, w, cx| {
                if !active {
                    finish(Decision::Cancel, w, cx);
                }
            })
            .content(move |_, _, _| content);
        corner.child(panel)
    }

    pub fn set_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| i.set_value(query.to_owned(), window, cx));
        self.search(query.to_owned(), cx);
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.input.focus_handle(cx), cx);
    }

    pub fn update(&mut self, choices: Choices, width: Pixels, switching: Option<String>, cx: &mut Context<Self>) {
        if self.choices == choices && self.width == width && self.switching == switching {
            return;
        }
        if self.choices != choices {
            self.choices = choices;
            if self.filter.is_some_and(|a| self.choices.source(a).is_none()) {
                self.filter = None;
            }
            if !self.keep_edit() {
                self.column = Column::Models;
                self.reset();
            }
        }
        self.switching = switching;
        self.width = width;
        cx.notify();
    }

    /// A background refresh can replace the offer or reorder results while the person is choosing an effort.
    fn keep_edit(&self) -> bool {
        if self.levels() {
            return false;
        }
        let Some(p) = &self.preview else { return false };
        let matches = self.choices.search(&self.query, self.filter);
        let Some(index) = matches.iter().position(|m| m.matches(p)) else { return false };
        let offer = matches[index].offer;
        if !offer.takes_effort(&p.effort) || !offer.offers_speed(&p.speed) {
            return false;
        }
        self.scroll.scroll_to_item(index);
        self.reveal_effort();
        true
    }

    pub(super) fn narrow(&self) -> bool {
        self.width < px(584.0)
    }

    pub(super) fn levels(&self) -> bool {
        self.browse_levels && self.query.is_empty() && !self.choices.levels().is_empty()
    }

    pub(super) fn search(&mut self, query: String, cx: &mut Context<Self>) {
        self.column = Column::Models;
        self.query = query;
        self.reset();
        cx.notify();
    }

    pub(super) fn reset(&mut self) {
        let current = self.choices.current.as_ref();
        if self.levels() {
            self.level_index = self.level_index.min(self.choices.levels().len().saturating_sub(1));
            self.preview = current
                .filter(|s| self.choices.level_index(s) == Some(self.level_index))
                .filter(|s| {
                    self.choices
                        .models(s.agent)
                        .and_then(|models| models.offer(&s.model))
                        .is_some_and(|o| o.takes_effort(&s.effort) && o.offers_speed(&s.speed))
                })
                .cloned()
                .or_else(|| self.choices.at(self.level_index).map(|p| p.selection));
            let index = self
                .choices
                .levels()
                .get(self.level_index)
                .and_then(|l| l.choices.iter().position(|c| self.preview.as_ref().is_some_and(|s| c.matches(s))));
            self.scroll.scroll_to_item(index.unwrap_or(0));
        } else {
            let matches = self.choices.search(&self.query, self.filter);
            let index = current
                .filter(|_| self.query.trim().is_empty())
                .and_then(|s| matches.iter().position(|m| m.matches(s)))
                .unwrap_or(0);
            self.preview = matches.get(index).map(|m| m.preview(&self.choices));
            self.scroll.scroll_to_item(index);
            self.reveal_effort();
        }
    }

    pub(super) fn apply(&self, window: &mut Window, cx: &mut App) {
        let Some(selection) = self.preview.clone() else { return };
        if self.assignment.is_some() && !self.assignment_plan().is_some_and(|p| p.allowed) {
            return;
        }
        let level_id = self
            .choices
            .at(self.level_index)
            .filter(|p| self.levels() && p.selection == selection)
            .and_then(|p| p.level_id);
        (self.finish)(Decision::Apply(Pick { selection, level_id }), window, cx);
    }

    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.query.is_empty() {
            (self.finish)(Decision::Cancel, window, cx);
        } else {
            self.clear(window, cx);
        }
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_query("", window, cx);
        self.focus(window, cx);
    }

    fn tab(&mut self, levels: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.browse_levels = levels;
        self.filter = None;
        self.clear(window, cx);
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let field = look::field("model-search", &self.input, look::FieldKind::Boxed, ControlSize::Regular)
            .accessibility_label("Search models, agents and efforts")
            .icon(gpui_kit::component::IconName::Search);
        let field = if self.query.is_empty() && self.assignment.is_some() {
            field
        } else if self.query.is_empty() {
            field.after(look::key(KeyKind::Capped, "secondary-j"))
        } else {
            field.after(
                look::icon_button("clear-model-search", ButtonKind::Quiet, ControlSize::Small, Glyph::Close)
                    .tooltip("Clear search")
                    .on_click(cx.listener(|t, _, w, cx| t.clear(w, cx))),
            )
        };
        if self.assignment.is_some() {
            return h_flex().child(field);
        }
        let mut tabs = look::switch(SwitchKind::Tracked);
        for (id, name, levels) in [("picker-levels", "Levels", true), ("picker-models", "Models", false)] {
            if levels && self.choices.levels().is_empty() {
                continue;
            }
            let this = cx.weak_entity();
            tabs = tabs.words(id, name, self.levels() == levels, move |w, cx| {
                let _ = this.update(cx, |t, cx| t.tab(levels, w, cx));
            });
        }
        h_flex().gap(Space::Small).child(grow().child(field)).child(tabs)
    }

    fn footer(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let manage = look::button("manage-models", ButtonKind::Quiet, ControlSize::Small, "Manage models…")
            .icon(Glyph::Settings)
            .on_click(cx.listener(|t, _, w, cx| (t.finish)(t.manage(), w, cx)));
        let footer = h_flex()
            .gap(Space::Small)
            .line_over(cx)
            .pt(Space::Small)
            .min_h(RowSize::Regular.height(window) + look::EDGE)
            .child(manage)
            .child(grow());
        let hint = |key, text| {
            h_flex().gap(Space::Small).child(look::key(KeyKind::Capped, key)).child(detail(text, window, cx))
        };
        let title = self.target.apply();
        if self.preview.is_none() && !self.query.is_empty() {
            return footer.child(hint("escape", "Clear search"));
        }
        if self.levels() && self.preview.is_some() {
            return footer.child(hint("enter", title));
        }
        let clear = !self.query.is_empty();
        let next = self.next_column(false);
        let label = match next {
            Column::Models => "Models",
            Column::Effort => "Effort",
            Column::Speed => "Speed",
        };
        let footer = footer
            .when(!self.narrow() && next != self.column, |v| v.child(hint("tab", label)))
            .when(clear, |v| v.child(hint("escape", "Clear")));
        footer.child(
            look::button("apply-model", ButtonKind::Main, ControlSize::Regular, title)
                .off(self.preview.is_none())
                .after(look::key(KeyKind::Plain, "enter"))
                .on_click(cx.listener(|t, _, w, cx| t.apply(w, cx))),
        )
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = Self::body_height(self.choices.levels().len(), window);
        let header = self.header(cx);
        let body = if self.levels() { self.scale(window, cx) } else { self.models(window, cx) };
        let (surface, content) = if let Some(assignment) = self.assignment {
            (div().w_full(), self.assignment_content(assignment, header, body.h(height), window, cx))
        } else {
            (
                look::over(cx).w(self.width.min(px(Self::WIDTH))).p(Space::Medium),
                v_flex().gap(Space::Small).child(header).child(body.h(height)).child(self.footer(window, cx)),
            )
        };
        surface
            .region(look::Region::AgentPicker)
            .occlude()
            .key_context("ModelPicker")
            .typeset(Type::Body, window)
            .on_action(cx.listener(|t, _: &LeavePicker, w, cx| t.escape(w, cx)))
            .on_action(cx.listener(|t, _: &NextOption, _, cx| t.cycle(false, cx)))
            .on_action(cx.listener(|t, _: &PreviousOption, _, cx| t.cycle(true, cx)))
            .when(self.levels(), |p| {
                p.capture_action(cx.listener(|t, _: &MoveLeft, _, cx| {
                    t.across(-1, cx);
                    cx.stop_propagation();
                }))
                .capture_action(cx.listener(|t, _: &MoveRight, _, cx| {
                    t.across(1, cx);
                    cx.stop_propagation();
                }))
            })
            .capture_action(cx.listener(|t, _: &MoveDown, _, cx| {
                t.step(1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|t, _: &MoveUp, _, cx| {
                t.step(-1, cx);
                cx.stop_propagation();
            }))
            .child(content)
    }
}

pub(super) fn heading(window: &Window) -> Div {
    h_flex().h(RowSize::Small.height(window)).flex_none().px(Space::Small).gap(Space::Small)
}

pub(super) fn detail(text: impl Into<gpui_kit::SharedString>, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(text.into())
}

pub(super) fn grow() -> Div {
    div().flex_1().min_w_0()
}

pub(super) fn number(value: usize, active: bool, window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    h_flex()
        .flex_none()
        .justify_center()
        .size(ControlSize::Small.height(window))
        .corners(Corner::Control)
        .bg(if active { c.brand } else { Strength::XSoft.of(c.text) })
        .text_color(if active { c.on_main } else { c.text_muted })
        .typeset(Type::Detail, window)
        .emphasis()
        .child(value.to_string())
}

pub(super) fn check(window: &Window, cx: &App) -> Icon {
    Icon::new(Glyph::Check).sized(IconSize::Regular, window).text_color(look::colors(cx).current)
}
