use client_core::refusals::couldnt;
use client_ui::{Picked, model_picker, plan_mode};
use gpui_kit::assets::IconName;
use gpui_kit::{
    Anchor, AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::{ButtonKind, Type, Typeset as _};
use protocol::capability::settings::{ModelCatalog, Settings};
use protocol::client::agent_catalog::Resolved;
use protocol::client::sessions::{SessionConfigure, SessionSelect};
use protocol::model::Session;

use super::view::ChatView;
use crate::chrome::TAPPED;

impl ChatView {
    fn chat_models(&self, session: &Session) -> Option<ModelCatalog> {
        let catalog = self.models.catalog().ok()??;
        match catalog.for_composer(session, &self.workspace.provider) {
            Resolved::Ready { models, .. } => Some(models.clone()),
            Resolved::Loading { .. }
            | Resolved::Failed { .. }
            | Resolved::Empty { .. }
            | Resolved::Unavailable { .. }
            | Resolved::Missing => None,
        }
    }

    pub(super) fn settings_row(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(session) = self.shown.as_ref().map(|shown| &shown.session) else { return Vec::new() };
        let mut row: Vec<AnyElement> = self.plus_menu(session, cx).into_iter().collect();
        let status = self.models.status_for_session(&self.hub, session, &self.workspace.provider, cx);
        let picker = status.unwrap_or_else(|| {
            let models = self.chat_models(session);
            let this = cx.weak_entity();
            let picked = move |picked: Picked, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |chat, cx| chat.pick(picked, cx));
            };
            let choice = session.composer_selection();
            model_picker("model-picker", models.as_ref(), &choice.model, choice.effort, None, picked).into_any_element()
        });
        row.push(picker);
        if session.mode.plan {
            let (_, copper) = look::plan_colors(look::colors(cx).inset, cx);
            let said = div().id("planning").typeset(Type::Detail, window).text_color(copper).child(plan_mode::LABEL);
            row.push(said.test_support().into_any_element());
        }
        row
    }

    fn plus_menu(&self, session: &Session, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.feed.snapshot().agents().of(session.agent)?.plan_mode()?;
        let (this, planning) = (cx.weak_entity(), session.mode.plan);
        let button = look::icon_button("composer-menu", ButtonKind::Borderless, TAPPED, IconName::Plus)
            .accessibility_label(plan_mode::LABEL)
            .menu(Anchor::BottomLeft, move |menu, _, _| {
                let this = this.clone();
                let row =
                    look::menu_row(plan_mode::LABEL).icon(IconName::Map).chosen(planning).on_choose(move |_, cx| {
                        let _ = this.update(cx, |chat, cx| chat.plan(!planning, cx));
                    });
                menu.row(row)
            });
        Some(button.into_any_element())
    }

    fn pick(&mut self, picked: Picked, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.as_ref().filter(|_| !self.selecting()) else { return };
        let models = self.chat_models(&shown.session);
        let change = picked.change(models.as_ref(), &shown.session.composer_selection().effort);
        let request = SessionSelect::picking(&shown.session, change);
        let id = request.id.clone();
        let changing = self.hub.ask(request);
        if let Some(shown) = &mut self.shown {
            shown.selecting = true;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let changed = changing.recv().await;
            let _ = this.update(cx, |chat, cx| {
                if let Some(shown) = chat.shown.as_mut().filter(|shown| shown.session.id == id) {
                    shown.selecting = false;
                    if let Err(e) = changed {
                        chat.say(&couldnt("change that", &e), cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn selecting(&self) -> bool {
        self.shown.as_ref().is_some_and(|shown| shown.selecting)
    }

    fn plan(&mut self, planning: bool, cx: &mut Context<Self>) {
        let Some(session) = self.shown.as_ref().map(|shown| shown.session.clone()) else { return };
        let records = self.feed.snapshot();
        let Some(agent) = records.agents().of(session.agent) else { return };
        if let Some(mode) = agent.mode_for(planning) {
            self.configure(&session, Settings { mode: Some(mode), ..Settings::default() }, cx);
        }
    }

    fn configure(&self, session: &Session, change: Settings, cx: &mut Context<Self>) {
        let id = session.id.clone();
        let changing = self.hub.ask(SessionConfigure { id, settings: change });
        cx.spawn(async move |this, cx| {
            if let Err(e) = changing.recv().await {
                let said = couldnt("change that", &e);
                let _ = this.update(cx, |chat, cx| chat.say(&said, cx));
            }
        })
        .detach();
    }
}
