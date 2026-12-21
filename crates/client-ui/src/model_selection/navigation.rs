use std::rc::Rc;

use gpui_kit::{App, Context, KeyBinding, KeyBindingContextPredicate, actions};
use protocol::model_scale::ModelPreferences;
use protocol::prompt::ModelSelection;

use super::models::speeds;
use super::picker::Column;
use super::{Decision, Picker};

#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = model_picker, no_json)]
pub enum ChooseModel {
    Search,
    At(usize),
    Lower,
    Higher,
}

actions!(model_picker, [NextOption, PreviousOption, LeavePicker]);

/// Only the search field takes these keys. A menu above the panel keeps its own bindings.
pub fn bind_picker_keys(prompt_context: &str, cx: &mut App) {
    let context = match KeyBindingContextPredicate::parse(prompt_context) {
        Ok(context) => Rc::new(context),
        Err(error) => panic!("invalid prompt context {prompt_context:?}: {error}"),
    };
    let key =
        |name: &str, action| match KeyBinding::load(name, Box::new(action), Some(context.clone()), false, None, cx) {
            Ok(key) => key,
            Err(error) => panic!("invalid picker binding {name:?}: {error}"),
        };
    let mut controls = vec![
        key("secondary-j", ChooseModel::Search),
        key("alt-secondary-left", ChooseModel::Lower),
        key("alt-secondary-right", ChooseModel::Higher),
    ];
    for i in 0..ModelPreferences::MAX_LEVELS {
        controls.push(key(&format!("secondary-{}", i + 1), ChooseModel::At(i)));
    }
    cx.bind_keys(controls);
    let in_search = Some("ModelPicker > Input");
    cx.bind_keys([
        KeyBinding::new("tab", NextOption, in_search),
        KeyBinding::new("shift-tab", PreviousOption, in_search),
        KeyBinding::new("escape", LeavePicker, in_search),
    ]);
}

impl Picker {
    pub(super) fn manage(&self) -> Decision {
        let level = if self.levels() {
            self.choices.levels().get(self.level_index).map(|level| level.id)
        } else {
            self.choices.preferences().and_then(|p| p.matching(self.choices.current.as_ref()?))
        };
        Decision::Manage(level)
    }

    pub(super) fn across(&mut self, delta: isize, cx: &mut Context<Self>) {
        if !self.levels() {
            return;
        }
        let visible = self.choices.visible_levels();
        let current = visible.iter().position(|&i| i == self.level_index);
        if let Some(&next) = stepped(&visible, current, delta) {
            self.level_index = next;
            self.reset();
            cx.notify();
        }
    }

    pub(super) fn cycle(&mut self, backwards: bool, cx: &mut Context<Self>) {
        if self.levels() {
            self.browse_levels = false;
            self.column = Column::Models;
            self.reset();
        } else {
            self.column = self.next_column(backwards);
        }
        cx.notify();
    }

    pub(super) fn next_column(&self, backwards: bool) -> Column {
        let mut columns = vec![Column::Models];
        if let Some(choice) = &self.preview
            && let Some(offer) = self.choices.models(choice.agent).and_then(|models| models.offer(&choice.model))
        {
            if !offer.efforts.is_empty() {
                columns.push(Column::Effort);
            }
            if self.assignment.is_none() && speeds(offer).len() > 1 {
                columns.push(Column::Speed);
            }
        }
        let index = columns.iter().position(|c| *c == self.column).unwrap_or(0);
        let step = if backwards { columns.len() - 1 } else { 1 };
        columns[(index + step) % columns.len()]
    }

    pub(super) fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.levels() {
            let options = self
                .choices
                .level_choices(self.level_index)
                .into_iter()
                .enumerate()
                .filter_map(|(i, c)| Some((i, self.choices.alternative(self.level_index, c)?.selection)))
                .collect::<Vec<_>>();
            let current = options.iter().position(|(_, s)| {
                self.preview.as_ref().is_some_and(|p| p.agent == s.agent && p.model == s.model && p.effort == s.effort)
            });
            if let Some((index, selection)) = stepped(&options, current, delta) {
                self.preview = Some(selection.clone());
                self.scroll.scroll_to_item(*index);
            }
        } else if self.column == Column::Models {
            let rows = self.choices.search(&self.query, self.filter);
            let current = self.preview.as_ref().and_then(|s| rows.iter().position(|m| m.matches(s)));
            if let Some(item) = stepped(&rows, current, delta) {
                self.preview = Some(item.preview(&self.choices));
                self.scroll.scroll_to_item(current.unwrap_or(0).saturating_add_signed(delta).min(rows.len() - 1));
            }
        } else if let Some(p) = &self.preview {
            self.preview = self.step_option(p, delta);
        }
        if !self.levels() {
            self.reveal_effort();
        }
        cx.notify();
    }

    pub(super) fn reveal_effort(&self) {
        if let Some(p) = &self.preview
            && let Some(offer) = self.choices.models(p.agent).and_then(|m| m.offer(&p.model))
            && let Some(index) =
                offer.efforts.iter().filter(|e| e.id().as_str().is_some()).position(|e| e.id() == &p.effort)
        {
            self.effort_scroll.scroll_to_item(index);
        }
    }

    fn step_option(&self, p: &ModelSelection, delta: isize) -> Option<ModelSelection> {
        let offer = self.choices.models(p.agent)?.offer(&p.model)?;
        let mut next = p.clone();
        if self.column == Column::Effort {
            let efforts: Vec<_> = offer.efforts.iter().filter(|e| e.id().as_str().is_some()).collect();
            if let Some(e) = stepped(&efforts, efforts.iter().position(|e| e.id() == &p.effort), delta) {
                next.effort = e.id().clone();
            }
        } else {
            let values = speeds(offer);
            if let Some(s) = stepped(&values, values.iter().position(|s| s == &p.speed), delta) {
                next.speed = s.clone();
            }
        }
        Some(next)
    }
}

fn stepped<T>(items: &[T], current: Option<usize>, delta: isize) -> Option<&T> {
    items.get(current.unwrap_or(0).saturating_add_signed(delta).min(items.len().checked_sub(1)?))
}
