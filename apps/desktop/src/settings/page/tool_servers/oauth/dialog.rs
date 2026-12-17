use std::borrow::Borrow;
use std::rc::Rc;

use client_ui::mcp_oauth::View;
use gpui_kit::component::input::InputState;
use gpui_kit::{App, Entity, Window};
use look::Dialog;

use super::{Field, Kept};

impl Borrow<Entity<InputState>> for Field {
    fn borrow(&self) -> &Entity<InputState> {
        &self.input
    }
}

pub(in super::super) fn draw(kept: &Entity<Kept>, window: &Window, cx: &App) -> Dialog {
    let page = kept.read(cx);
    let state = &page.oauth;
    let Some(screen) = state.screens.last() else { return look::dialog("OAuth clients") };
    let (go, close) = (kept.clone(), kept.clone());
    View {
        project: &page.project.name,
        clients: &state.clients,
        draft: state.draft.as_ref(),
        problem: state.problem.as_deref(),
        loading: state.loading.is_some(),
        saving: state.saving.is_some(),
        can_confirm: page.can_ask()
            && (!matches!(screen, Screen::Settings) || page.signing_in.read(cx).blocking().is_none()),
        act: Rc::new(move |action, window, cx| go.update(cx, |page, cx| page.oauth_action(action, window, cx))),
        window,
        cx,
    }
    .dialog(screen)
    .on_close(move |_, cx| {
        close.update(cx, |page, cx| {
            page.oauth.reset();
            page.form = None;
            cx.notify();
        });
    })
}

pub(super) type Screen = client_ui::mcp_oauth::Screen<Field>;
