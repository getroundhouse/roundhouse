//! A chat changes one setting at a time. The caller supplies the accepted settings on every draw, including while the
//! popover is open, so a refusal never leaves the next two columns offering another agent’s settings.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, Div, ElementId, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    Role, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, relative,
};
use look::{
    ButtonKind, ControlSize, IconSize, IconSizing as _, InRegion as _, Lined as _, RowSize, Space, Type, Typeset as _,
};
use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::model::{AgentDescription, AgentKind, ModelName, SwitchBlock};

use super::keys::{self, Column};
use crate::{Picked, model_label};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatChoice {
    Agent(AgentKind),
    Setting(Picked),
}

type OnPick = Rc<dyn Fn(ChatChoice, &mut Window, &mut App)>;

struct OptionRow {
    name: SharedString,
    choice: ChatChoice,
    chosen: bool,
    off: bool,
}

impl OptionRow {
    fn new(name: &str, choice: ChatChoice, chosen: bool) -> Self {
        Self { name: name.to_owned().into(), choice, chosen, off: false }
    }
}

#[derive(IntoElement)]
#[must_use]
pub struct AgentPicker {
    id: &'static str,
    model: String,
    effort: Option<String>,
    agents: Vec<OptionRow>,
    models: Vec<OptionRow>,
    efforts: Vec<OptionRow>,
    reason: Option<String>,
    switching: Option<SharedString>,
    on_pick: OnPick,
}

impl RenderOnce for AgentPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.popover(window, cx)
    }
}

impl AgentPicker {
    /// `models` is the active catalog for `current` (if available). Only the names of the other agents are needed.
    pub fn new(
        id: &'static str,
        agents: &[AgentDescription],
        current: AgentKind,
        models: Option<&ModelCatalog>,
        model: &ModelName,
        effort: &Effort,
        on_pick: impl Fn(ChatChoice, &mut Window, &mut App) + 'static,
    ) -> Self {
        let agents = agents
            .iter()
            .filter(|agent| agent.kind != AgentKind::Unknown)
            .map(|agent| OptionRow::new(&agent.name, ChatChoice::Agent(agent.kind), agent.kind == current))
            .collect();
        let mut model_rows: Vec<_> = models
            .map_or_default(|catalog| catalog.offered.as_slice())
            .iter()
            .map(|offer| {
                let choice = ChatChoice::Setting(Picked::Model(offer.model.clone()));
                OptionRow::new(&offer.label, choice, offer.model == *model)
            })
            .collect();
        if model_rows.is_empty() {
            let choice = ChatChoice::Setting(Picked::Model(model.clone()));
            model_rows.push(OptionRow::new(model.as_str(), choice, true));
        }
        let efforts: Vec<_> = models
            .map_or_default(|catalog| catalog.effort_offers(model))
            .iter()
            .filter_map(|level| {
                let choice = ChatChoice::Setting(Picked::Effort(level.id().clone()));
                Some(OptionRow::new(level.label()?, choice, level.id() == effort))
            })
            .collect();
        let effort = efforts
            .iter()
            .find(|row| row.chosen)
            .map(|row| row.name.to_string())
            .or_else(|| effort.label().map(str::to_owned));
        Self {
            id,
            model: model_label(model, models).to_owned(),
            effort,
            agents,
            models: model_rows,
            efforts,
            reason: None,
            switching: None,
            on_pick: Rc::new(on_pick),
        }
    }

    pub fn switching_note(mut self, note: Option<String>) -> Self {
        self.switching = note.map(Into::into);
        self
    }

    pub fn availability(mut self, block: Option<SwitchBlock>, needs_login: &[AgentKind]) -> Self {
        let blocked = block.map(|reason| match reason {
            SwitchBlock::Turn => "Wait for this turn to finish before switching agents.",
            SwitchBlock::Background => "Wait for background work to finish before switching agents.",
            SwitchBlock::Queue => "Send or remove queued prompts before switching agents.",
            SwitchBlock::Unavailable => "Wait until the chat is idle to switch agents.",
        });
        let mut reasons = Vec::new();
        for row in &mut self.agents {
            if let ChatChoice::Agent(kind) = row.choice {
                let login = needs_login.contains(&kind);
                row.off = !row.chosen && (blocked.is_some() || login);
                if row.off && login {
                    reasons.push(format!("Sign in to use {}.", row.name));
                }
            }
        }
        self.reason = blocked.map(str::to_owned).or_else(|| (!reasons.is_empty()).then(|| reasons.join(" ")));
        self
    }

    pub fn popover(self, window: &mut Window, cx: &mut App) -> Popover {
        let focus = window.use_keyed_state((ElementId::from(self.id), "panel"), cx, |_, cx| cx.focus_handle());
        let focus = focus.read(cx).clone();
        Popover::new((ElementId::from("agent-picker"), self.id))
            .anchor(Anchor::BottomLeft)
            .offset(Space::XSmall.size())
            .appearance(false)
            .trigger(self.button(cx))
            .track_focus(&focus)
            .content(move |_, window, cx| self.panel(&focus, window, cx).region(look::Region::AgentPicker))
    }

    pub(crate) fn button(&self, cx: &App) -> look::Button {
        model_button(self.id, self.model.clone(), self.effort.clone(), cx).with_caret()
    }

    /// The hub has named the chat's model and effort without describing its agent.
    pub fn unavailable(id: &'static str, model: &ModelName, effort: &Effort, cx: &App) -> impl IntoElement + use<> {
        model_button(id, model.as_str().to_owned(), effort.label().map(str::to_owned), cx)
            .menu(Anchor::BottomLeft, |menu, _, _| menu.label("The hub hasn’t listed this agent’s choices."))
    }

    pub(crate) fn panel(&self, focus: &FocusHandle, window: &mut Window, cx: &mut App) -> Div {
        let (agents, left) = self.column("Agent", &self.agents, window, cx);
        let (models, middle) = self.column("Model", &self.models, window, cx);
        let (efforts, right) = self.column("Effort", &self.efforts, window, cx);
        let columns = h_flex()
            .items_stretch()
            .w_full()
            .child(agents.w(relative(0.31)))
            .child(models.w(relative(0.42)).line_left(cx).line_right(cx))
            .child(efforts.flex_1());
        let keys = [left, middle, right];
        // A turn can start or a catalog change while the focused row is in the panel.
        if focus.contains_focused(window, cx)
            && !focus.is_focused(window)
            && keys.iter().all(|column| column.focused(window).is_none())
        {
            focus.focus(window, cx);
        }
        look::over(cx)
            .track_focus(focus)
            .flex()
            .flex_col()
            .w(look::DialogWidth::Regular.width())
            .child(columns)
            .on_key_down(move |event, window, cx| keys::navigate(&keys, event, window, cx))
            .when_some(self.reason.clone(), |panel, reason| {
                panel.child(
                    div()
                        .line_over(cx)
                        .px(Space::Medium)
                        .py(Space::Small)
                        .typeset(Type::Detail, window)
                        .text_color(look::colors(cx).text_muted)
                        .child(reason),
                )
            })
    }

    fn column(&self, title: &'static str, rows: &[OptionRow], window: &mut Window, cx: &mut App) -> (Div, Column) {
        let heading = h_flex()
            .px(Space::Small)
            .h(RowSize::Small.height(window))
            .typeset(Type::Detail, window)
            .text_color(look::colors(cx).text_muted)
            .justify_between()
            .child(title)
            .when(rows.len() > usize::from(VISIBLE_ROWS), |heading| {
                heading.child(look::count(look::CountKind::HowMany, rows.len()))
            });
        let selected = rows.iter().position(|row| row.chosen);
        let list_id = (ElementId::from(self.id), title);
        let state = window.use_keyed_state(list_id, cx, |_, _| (ScrollHandle::new(), None));
        let scroll = state.update(cx, |(scroll, previous), _| {
            if selected != *previous {
                *previous = selected;
                scroll.scroll_to_item(selected.unwrap_or(0));
            }
            scroll.clone()
        });
        let mut keys = Column { scroll, rows: Vec::new(), chosen: selected };
        let list = v_flex()
            .id(title)
            .role(Role::ListBox)
            .aria_label(title)
            .max_h(RowSize::Small.height(window) * f32::from(VISIBLE_ROWS))
            .overflow_y_scroll()
            .track_scroll(&keys.scroll)
            .children(rows.iter().enumerate().map(|(index, row)| {
                let id = ElementId::from((title, index));
                let focus = window.use_keyed_state((id.clone(), self.id), cx, |_, cx| cx.focus_handle().tab_stop(true));
                if !row.off {
                    keys.rows.push((index, focus.read(cx).clone()));
                }
                self.row(id, row, focus.read(cx), window, cx)
            }));
        (v_flex().min_w_0().p(look::ROWS_INSET).child(heading).child(list), keys)
    }

    fn row(&self, id: ElementId, row: &OptionRow, focus: &FocusHandle, window: &Window, cx: &App) -> look::ListRow {
        let label = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .when(row.off, |label| label.text_color(look::colors(cx).text_faint))
            .child(row.name.clone());
        let (on_pick, choice, chosen) = (self.on_pick.clone(), row.choice.clone(), row.chosen);
        let note = match &choice {
            ChatChoice::Setting(Picked::Model(_)) if !row.chosen => self.switching.clone(),
            ChatChoice::Setting(_) | ChatChoice::Agent(_) => None,
        };
        look::list_row(id, RowSize::Small)
            .listed(row.name.clone())
            .chosen(row.chosen)
            .off(row.off)
            .track_focus(focus)
            .tooltip(note.unwrap_or_else(|| row.name.clone()))
            .child(label)
            .children(row.chosen.then(|| Icon::new(IconName::Check).sized(IconSize::Small, window)))
            // The selected row still holds focus after a click, so Escape continues to reach the popover.
            .on_click(move |_, window, cx| {
                if !chosen {
                    on_pick(choice.clone(), window, cx);
                }
            })
    }
}

fn model_button(id: &'static str, model: String, effort: Option<String>, cx: &App) -> look::Button {
    look::button(id, ButtonKind::Borderless, ControlSize::Small, model)
        .when_some(effort, |button, level| button.after(div().text_color(look::colors(cx).text_muted).child(level)))
}

const VISIBLE_ROWS: u16 = 6;
