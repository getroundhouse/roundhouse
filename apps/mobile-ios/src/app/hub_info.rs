use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement as _, Styled as _, Window, div};
use look::{ButtonKind, Space, Type, Typeset as _};

use super::{Followed, MobileApp};
use crate::chrome;
use crate::hub_link::LinkState;

impl MobileApp {
    pub(super) fn hub_screen(&self, followed: &Followed, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let back = chrome::back(cx, |app, _, cx| app.show_panel(None, cx));
        let link = followed.link.read(cx);
        let hub = link.paired();
        let why = match link.state() {
            LinkState::Unreachable(why) | LinkState::HubOlder(why) | LinkState::Refused(why) => Some(why.clone()),
            LinkState::Connecting | LinkState::Updating { .. } | LinkState::Ready => None,
        };
        let muted = look::colors(cx).text_muted;
        let heading = |text: &'static str| {
            div().pt(Space::Large).typeset(Type::Detail, window).emphasis().text_color(muted).child(text)
        };
        let detail = |text: String| div().typeset(Type::Detail, window).text_color(muted).child(text);
        let forget = look::button("forget", ButtonKind::Removes, chrome::TAPPED, "Forget this hub")
            .full_width()
            .on_click(cx.listener(|app, _, window, cx| app.forget(window, cx)));
        let header = chrome::header(hub.hub_name.clone().into(), None, Some(&back), Vec::new(), window, cx);
        let error = self.error.clone().map(chrome::error);
        let body = v_flex()
            .flex_1()
            .px(Space::Large)
            .pb(crate::safe_area::insets(window, cx).safe_area.bottom + Space::Large.size())
            .child(heading("Connection"))
            .child(div().typeset(Type::Body, window).child(chrome::connection(link.state())))
            .when_some(why, |d, why| d.child(detail(why)))
            .child(heading("Looks for it by its key"))
            .child(
                div()
                    .typeset_code(window, cx)
                    .child(client_dial::where_it_is(hub.hub_key.as_str(), hub.relay.as_deref()).join("\n")),
            )
            .child(detail(
                "The hub's computer needs to be awake and online, and the phone too. It needs no VPN.".into(),
            ))
            .child(div().flex_1())
            .child(forget);
        back.by_swiping(crate::safe_area::screen(window, cx))
            .child(header)
            .children(error)
            .child(body)
            .into_any_element()
    }
}
