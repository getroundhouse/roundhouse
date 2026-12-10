use client_core::refusals::couldnt;
use client_ui::{Picked, model_picker, plan_mode};
use gpui_kit::assets::IconName;
use gpui_kit::{
    Anchor, AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::{ButtonKind, Type, Typeset as _};
use protocol::capability::settings::Settings;
use protocol::client::sessions::SessionConfigure;
use protocol::model::Session;

use super::view::ChatView;
use crate::chrome::TAPPED;

impl ChatView {
    /// `again` asks even if it's been asked, as Retry does.
    pub(super) fn follow_models(&mut self, again: bool, cx: &mut Context<Self>) {
        let Some(session) = self.shown.as_ref().map(|shown| shown.session.clone()) else { return };
        let records = self.feed.snapshot();
        self.models.follow_chat(&self.hub, &records, &session, again, cx, |chat| &mut chat.models);
    }

    pub(super) fn settings_row(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(session) = self.shown.as_ref().map(|shown| &shown.session) else { return Vec::new() };
        let records = self.feed.snapshot();
        let mut row: Vec<AnyElement> = self.plus_menu(session, cx).into_iter().collect();
        let status = self.models.status(&records, cx, |chat, cx| chat.follow_models(true, cx));
        let picker = status.unwrap_or_else(|| {
            let agent = self.models.chat_agent(&records, session);
            let this = cx.weak_entity();
            let picked = move |picked: Picked, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |chat, cx| chat.pick(picked, cx));
            };
            let effort = session.effort.clone();
            model_picker("model-picker", agent.as_ref(), &session.model, effort, None, picked).into_any_element()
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
        let Some(session) = self.shown.as_ref().map(|shown| shown.session.clone()) else { return };
        let agent = self.models.chat_agent(&self.feed.snapshot(), &session);
        self.configure(&session, picked.change(agent.as_ref(), &session.effort), cx);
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
