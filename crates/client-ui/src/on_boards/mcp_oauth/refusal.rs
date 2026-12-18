use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _,
    Window, div,
};
use look::{Corner, IconSize, IconSizing as _, Shaped as _, Space, Strength, Type, Typeset as _};

#[derive(Clone, Copy)]
pub enum Refusal {
    Scopes,
    Provider,
    Denied,
}

impl Refusal {
    pub(super) fn message(self, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let words = match self {
            Self::Scopes => "Google rejected this set of permissions. Edit Drive permissions and try again.",
            Self::Provider => {
                "Google returned “admin_policy_enforced”. Look up this error code in Google’s documentation."
            }
            Self::Denied => "Access wasn’t granted. Check the account in your browser when you try again.",
        };
        let colors = look::colors(cx);
        let icon = Icon::new(IconName::CircleX).sized(IconSize::Large, window).text_color(colors.error);
        let message = h_flex()
            .w_full()
            .items_start()
            .typeset(Type::Body, window)
            .text_color(colors.text)
            .gap(Space::Medium)
            .corners(Corner::Card)
            .bg(Strength::XSoft.of(colors.error))
            .p(Space::Medium)
            .child(div().flex_none().pt(Space::XSmall).child(icon))
            .child(div().flex_1().min_w_0().child(words));
        div().id("oauth-problem").role(Role::Status).aria_label(words).child(message)
    }
}
