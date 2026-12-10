use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div, px,
};
use look::{Hand as _, IconSizing as _, Typeset as _};
use protocol::model::SessionId;

use super::WorkspacePane;

/// The chat it's from shows that chat when clicked.
pub(super) struct Band {
    /// Its link to the chat is known by `{id}-band-chat`.
    pub(super) id: &'static str,
    pub(super) icon: Icon,
    pub(super) from: Option<(SessionId, String)>,
    pub(super) title: String,
    pub(super) after: Option<AnyElement>,
    pub(super) end: Option<AnyElement>,
}

impl Band {
    pub(super) fn element(self, window: &Window, cx: &Context<WorkspacePane>) -> AnyElement {
        let colors = look::colors(cx);
        let from = self.from.map(|(chat, name)| {
            let link = div()
                .id(SharedString::from(format!("{}-band-chat", self.id)))
                .min_w_0()
                .max_w(px(240.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .typeset(look::Type::Body, window)
                .text_color(colors.text_faint)
                .hand()
                .hover(|d| d.text_color(colors.text))
                .role(Role::Link)
                .aria_label(name.clone())
                .on_click(cx.listener(move |t, _, _, cx| t.activate(chat.clone(), cx)))
                .child(name)
                .test_support();
            // It gives way well before what it's about does, which is what the page is about.
            let slash = div().flex_none().typeset(look::Type::Body, window).text_color(colors.text_faint).child("/");
            h_flex().flex_shrink(100.0).min_w(px(56.0)).gap(look::Space::Small).child(link).child(slash)
        });
        let title = div()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .typeset(look::Type::Body, window)
            .emphasis()
            .child(self.title);
        look::bar(look::BarKind::Words, look::BarSize::Regular)
            .child(self.icon.sized(look::IconSize::Large, window).text_color(colors.text_faint))
            .children(from)
            .child(title)
            .children(self.after)
            .when_some(self.end, look::Bar::end)
            .into_any_element()
    }
}
