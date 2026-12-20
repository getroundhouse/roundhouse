use std::sync::{Arc, LazyLock};

use client_core::mcp_oauth::{GOOGLE, provider};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    App, ClickEvent, Div, Image, ImageFormat, ParentElement as _, Pixels, Styled as _, Window, div, img, px,
};
use look::{IconSize, IconSizing as _, RowSize, Space, Typeset as _};

use super::parts::hint;

pub(crate) fn providers<'a, F>(
    groups: impl ExactSizeIterator<Item = (&'a str, usize)>,
    highlighted: Option<usize>,
    open: impl Fn(&str) -> F,
    window: &Window,
    cx: &App,
) -> Div
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let count = groups.len();
    let mut list = crate::collections::frame(cx);
    for (i, (issuer, clients)) in groups.enumerate() {
        let row = look::list_row(format!("oauth-provider-{i}"), RowSize::Large)
            .link(format!("{}, {issuer}", provider(issuer)))
            .tooltip(issuer.to_owned())
            .framed_row(i == 0, i + 1 == count)
            .highlighted(highlighted == Some(i))
            .child(label(issuer, clients, window, cx))
            .on_click(open(issuer));
        list = list.child(row);
    }
    list
}

const NAME: Pixels = px(130.0);

fn label(issuer: &str, clients: usize, window: &Window, cx: &App) -> Div {
    let domain = domain(issuer);
    let (name, detail) = if known(issuer) {
        (provider(issuer), domain)
    } else {
        let start = domain.find("://").map_or(0, |i| i + 3);
        domain.split_at(domain[start..].find('/').map_or(domain.len(), |i| start + i))
    };
    let name = div().emphasis().truncate().child(name.to_owned());
    let mut address = h_flex().min_w_0().flex_1();
    if let Some((start, end)) =
        detail.rsplit_once('/').filter(|(start, end)| !start.is_empty() && end.chars().count() <= 18)
    {
        address = address
            .child(div().min_w_0().truncate().child(start.to_owned()))
            .child(div().flex_none().child(format!("/{end}")));
    } else {
        address = address.child(div().truncate().child(detail.to_owned()));
    }
    let address = hint(address, window, cx).min_w_0();
    let label = h_flex().gap(Space::Medium).child(name.w(NAME).flex_none()).child(address.flex_1());
    let number = match clients {
        1 => "1 client".into(),
        n => format!("{n} clients"),
    };
    let next =
        Icon::new(IconName::ChevronRight).sized(IconSize::Regular, window).text_color(look::colors(cx).text_muted);
    h_flex()
        .flex_1()
        .min_w_0()
        .gap(Space::Medium)
        .child(mark(issuer, window, cx))
        .child(label.flex_1().min_w_0())
        .child(hint(number, window, cx).flex_none())
        .child(next)
}

fn domain(issuer: &str) -> &str {
    issuer.strip_prefix("https://").unwrap_or(issuer)
}

pub(super) fn known(issuer: &str) -> bool {
    provider(issuer) != domain(issuer)
}

fn mark(issuer: &str, window: &Window, cx: &App) -> Div {
    let size = IconSize::Large.size(window);
    let slot = h_flex().flex_none().size(size).justify_center();
    if issuer == GOOGLE {
        // The issuer covers several services. Use the Google mark from SVG Logos (CC0), google-icon.svg
        // at 875d71c5a8e4aa90a33f8b3ea15b8945de9cc183, instead of picking one service.
        static GOOGLE_ICON: LazyLock<Arc<Image>> =
            LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("google.png").to_vec())));
        slot.child(img(Arc::clone(&GOOGLE_ICON)).size(size))
    } else if let Some(icon) = look::integration_icon(issuer, window, cx) {
        slot.child(icon)
    } else {
        slot.child(Icon::new(IconName::Globe).sized(IconSize::Large, window).text_color(look::colors(cx).text_muted))
    }
}
