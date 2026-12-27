//! What a chat may do on a computer without asking, under each command it ran there.

use std::rc::Rc;

use client_core::Hub;
use client_ui::{use_command, use_subscription};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, Div, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div,
};
use look::{ButtonKind, ControlSize, Space, Type, Typeset as _};
use protocol::computer::ComputerAccessClient;
use protocol::model::{DeviceId, SessionId};

use crate::rows::block;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Any command runs without asking.
    Allowed,
    /// It was allowed as this was drawn, and isn't any more.
    Revoked,
    Asks,
    RevokeFailed(String),
}

pub(crate) fn standing(
    id: impl Into<ElementId>,
    computer: &str,
    standing: Standing,
    revoke: impl Fn(&mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Div {
    let may_revoke = matches!(standing, Standing::Allowed | Standing::RevokeFailed(_));
    let words = match standing {
        Standing::RevokeFailed(why) => why,
        Standing::Allowed => format!("This chat can run commands on {computer} without asking."),
        Standing::Revoked => format!("Access revoked. The next command on {computer} needs approval."),
        Standing::Asks => format!("The next command on {computer} needs approval."),
    };
    let button = may_revoke.then(|| {
        look::button(id, ButtonKind::Outlined, ControlSize::Small, "Revoke")
            .on_click(move |_, window, cx| revoke(window, cx))
    });
    v_flex().child(block::separator()).child(row(words, window, cx).children(button))
}

fn row(words: String, window: &Window, cx: &App) -> Div {
    h_flex()
        .px(Space::Medium)
        .py(Space::Small)
        .gap(Space::Small)
        .child(div().flex_1().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(words))
}

/// Follows the hub's permissions while it's drawn.
#[derive(IntoElement)]
pub(crate) struct ChatAccess {
    pub(crate) id: ElementId,
    pub(crate) hub: Hub,
    pub(crate) chat: SessionId,
    pub(crate) device: DeviceId,
    pub(crate) computer: Option<SharedString>,
    /// Has what this is in measured again, as what it says can change its height.
    pub(crate) changed: Rc<dyn Fn(&mut App)>,
}

impl RenderOnce for ChatAccess {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, hub, chat, device, computer, changed } = self;
        let key = |part: &'static str| ElementId::from((id.clone(), part));
        let access = hub.client::<ComputerAccessClient>();
        let permissions = use_subscription(key("permissions"), access.permissions(), window, cx);
        let revoking = use_command(key("revoking"), window, cx);
        let before = window.use_keyed_state(key("said"), cx, |_, _| None::<(SharedString, Standing)>);
        let permissions = permissions.fresh().ok().flatten();
        let grant = permissions.as_ref().and_then(|all| all.commands_in(&chat, &device));
        let previous = before.read(cx).as_ref();
        let said = permissions.as_ref().and_then(|_| {
            // The hub can grant access even if the command's reply never reaches the chat.
            let name = computer
                .or_else(|| grant.map(|g| g.computer.clone().into()))
                .or_else(|| previous.map(|(name, _)| name.clone()))?;
            let state = match (grant, revoking.status(cx).failure()) {
                (Some(_), Some(why)) => Standing::RevokeFailed(why.to_owned()),
                (Some(_), None) => Standing::Allowed,
                (None, _) if previous.is_none_or(|(_, state)| *state == Standing::Asks) => Standing::Asks,
                (None, _) => Standing::Revoked,
            };
            Some((name, state))
        });
        if said != *before.read(cx) {
            before.update(cx, |before, _| before.clone_from(&said));
            cx.defer(move |cx| changed(cx));
        }
        let Some((computer, said)) = said else { return div() };
        let grant = grant.map(|g| g.id.clone());
        let revoke = move |_: &mut Window, cx: &mut App| {
            if let Some(grant) = &grant {
                revoking.start("revoke access", access.revoke(grant.clone()), cx);
            }
        };
        standing(key("revoke"), &computer, said, revoke, window, cx)
    }
}
