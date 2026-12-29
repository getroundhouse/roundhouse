use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, RenderOnce, Styled as _, Window, div, px};
use look::{ButtonKind, Space, Type, Typeset as _};

use super::local;
use super::parts::button;

/// The Local provider, open on whose logins it uses. Scenes give the sidebar, then the list of providers.
#[derive(IntoElement)]
pub struct AwsOnLocal {
    scenes: Vec<AnyElement>,
}

pub fn aws_on_local() -> AwsOnLocal {
    AwsOnLocal { scenes: Vec::new() }
}

impl ParentElement for AwsOnLocal {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.scenes.extend(children);
    }
}

impl RenderOnce for AwsOnLocal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = look::colors(cx);
        let mut scenes = self.scenes.into_iter();
        let sidebar =
            v_flex().flex_none().w(px(290.0)).h_full().overflow_hidden().bg(colors.sidebar).children(scenes.next());
        let add = button("add-provider", ButtonKind::Main, "Add provider").icon(Lucide::Plus);
        let details = v_flex()
            .gap(px(34.0))
            .child(h_flex().pt(px(6.0)).justify_end().child(add))
            .child(local::details(window, cx));
        h_flex()
            .items_start()
            .w(px(1320.0))
            .h(px(860.0))
            .overflow_hidden()
            .bg(colors.pane)
            .text_color(colors.text)
            .typeset(Type::Body, window)
            .child(sidebar)
            .children(scenes.next())
            .child(div().flex_1().min_w_0().h_full().px(Space::XXLarge).pt(px(56.0)).child(details))
    }
}
