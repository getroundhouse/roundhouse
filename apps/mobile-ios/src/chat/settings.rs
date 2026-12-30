use client_core::refusals::worded;
use client_ui::{Picked, model_picker, plan_mode};
use gpui_kit::assets::IconName;
use gpui_kit::{
    Anchor, AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::{ButtonKind, Type, Typeset as _};
use protocol::capability::settings::ModelCatalog;
use protocol::client::agent_catalog::Resolved;
use protocol::client::chat_controls::{ChatControlState, ChatControlsClient, ModelPick};
use protocol::model::AgentDescription;

use super::photos::PhotoSource;
use super::view::ChatView;
use crate::chrome::TAPPED;

impl ChatView {
    fn chat_models(&self, chat: &ChatControlState) -> Option<ModelCatalog> {
        let catalog = self.models.catalog().ok()??;
        match catalog.for_composer(chat, &self.workspace.provider) {
            Resolved::Ready { models, .. } => Some(models.clone()),
            Resolved::Loading { .. }
            | Resolved::Failed { .. }
            | Resolved::Empty { .. }
            | Resolved::Unavailable { .. }
            | Resolved::Missing => None,
        }
    }

    pub(super) fn settings_row(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(chat) = self.shown.as_ref().map(|shown| &shown.chat.controls) else { return Vec::new() };
        let mut row = vec![self.plus_menu(chat, cx)];
        let status = self.models.status_for_chat(&self.hub, chat, &self.workspace.provider, cx);
        let picker = status.unwrap_or_else(|| {
            let models = self.chat_models(chat);
            let this = cx.weak_entity();
            let picked = move |picked: Picked, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |chat, cx| chat.pick(picked, cx));
            };
            let choice = chat.composer_selection();
            model_picker("model-picker", models.as_ref(), &choice.model, choice.effort, None, picked).into_any_element()
        });
        row.push(picker);
        if chat.agent.mode.plan {
            let (_, copper) = look::plan_colors(look::colors(cx).inset, cx);
            let said = div().id("planning").typeset(Type::Detail, window).text_color(copper).child(plan_mode::LABEL);
            row.push(said.test_support().into_any_element());
        }
        row
    }

    fn plus_menu(&self, chat: &ChatControlState, cx: &mut Context<Self>) -> AnyElement {
        let has_plan = self
            .feed
            .snapshot()
            .agents()
            .of(chat.agent.selection.agent)
            .and_then(AgentDescription::plan_mode)
            .is_some();
        let (this, planning) = (cx.weak_entity(), chat.agent.mode.plan);
        let button = look::icon_button("composer-menu", ButtonKind::Borderless, TAPPED, IconName::Plus)
            .accessibility_label("More options")
            .menu(Anchor::BottomLeft, move |menu, _, _| {
                let photo = |label, icon: IconName, source| {
                    let this = this.clone();
                    look::menu_row(label).icon(icon).on_choose(move |_, cx| {
                        let _ = this.update(cx, |chat, cx| chat.pick_photos(source, cx));
                    })
                };
                let menu = menu.row(photo("Take Photo", IconName::Camera, PhotoSource::Camera)).row(photo(
                    "Choose Photos",
                    IconName::Images,
                    PhotoSource::Library,
                ));
                if !has_plan {
                    return menu;
                }
                let this = this.clone();
                let row =
                    look::menu_row(plan_mode::LABEL).icon(IconName::Map).chosen(planning).on_choose(move |_, cx| {
                        let _ = this.update(cx, |chat, cx| chat.plan(!planning, cx));
                    });
                menu.separator().row(row)
            });
        button.into_any_element()
    }

    fn pick(&mut self, picked: Picked, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        if self.settings.get(&shown.chat.id).is_some_and(|edits| edits.selecting_model(&shown.chat.controls)) {
            return;
        }
        let models = self.chat_models(&shown.chat.controls);
        let current = shown.chat.controls.composer_selection();
        let change = picked.change(models.as_ref(), &current.effort);
        let pick = ModelPick {
            agent: current.agent,
            model: change.model.unwrap_or(current.model),
            effort: change.effort.unwrap_or(current.effort),
            speed: change.speed,
            level_id: None,
        };
        let id = shown.chat.id.clone();
        let round = self.round;
        let changing = self.hub.send(|api: ChatControlsClient| api.choose_model(id.clone(), pick));
        self.settings.entry(id.clone()).or_default().selecting = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let changed = worded("change that", changing.await);
            let _ = this.update(cx, |chat, cx| {
                if chat.round == round
                    && let Some(edits) = chat.settings.get_mut(&id)
                    && let Err(message) = edits.picked(changed)
                    && chat.chat() == Some(&id)
                {
                    chat.say(&message, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn plan(&mut self, planning: bool, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let agent = shown.chat.controls.agent.selection.agent;
        let records = self.feed.snapshot();
        let Some(mode) = records.agents().of(agent).and_then(|a| a.mode_for(planning)) else { return };
        let id = shown.chat.id.clone();
        let edits = self.settings.entry(id.clone()).or_default();
        if edits.plan_asked.is_some() {
            return;
        }
        edits.plan_asked = Some(planning);
        let round = self.round;
        let changing = self.hub.send(|api: ChatControlsClient| api.set_mode(id.clone(), agent, mode));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let changed = worded("change that", changing.await);
            let _ = this.update(cx, |chat, cx| {
                if chat.round == round
                    && let Some(edits) = chat.settings.get_mut(&id)
                    && let Err(message) = edits.planned(changed)
                    && chat.chat() == Some(&id)
                {
                    chat.say(&message, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
