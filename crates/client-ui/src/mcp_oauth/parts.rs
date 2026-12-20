use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    App, Div, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};
use look::{Button, IconSize, IconSizing as _, Space, Tooltipped as _, Type, Typeset as _};

pub(super) fn hint(text: impl IntoElement, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(text)
}

pub(super) fn row(icon: Lucide, content: Div, window: &Window, cx: &App) -> Div {
    let mark = Icon::new(icon).sized(IconSize::Large, window).text_color(look::colors(cx).text_muted);
    h_flex().gap(Space::Medium).child(div().self_start().pt(Space::XSmall).child(mark)).child(content)
}

pub(super) fn redirect(window: &Window, cx: &App) -> Div {
    let uri = protocol::client::mcp_oauth::registered_redirect();
    h_flex().justify_between().child(hint("Redirect URI", window, cx)).child(
        h_flex().gap(Space::Small).child(uri.clone()).child(look::copy_button(
            "copy",
            uri,
            "Copy redirect URI",
            window,
            cx,
        )),
    )
}

pub(super) fn id_preview(id: &str, window: &Window, cx: &App) -> Div {
    let preview =
        if id.chars().count() > 44 { format!("{}…", id.chars().take(26).collect::<String>()) } else { id.to_owned() };
    let text = div()
        .id(SharedString::from(format!("client-id-{id}")))
        .aria_label(id.to_owned())
        .says(id.to_owned(), window)
        .typeset_code(window, cx)
        .text_color(look::colors(cx).text_muted)
        .overflow_hidden()
        .text_ellipsis()
        .child(preview);
    div().min_w_0().child(text)
}

pub(super) fn full_id(id: &str, window: &Window, cx: &App) -> Div {
    let label = h_flex().gap(Space::XSmall).child(hint("Client ID", window, cx)).child(look::copy_button(
        "copy-id",
        id.to_owned(),
        "Copy client ID",
        window,
        cx,
    ));
    let value = h_flex().flex_wrap().typeset_code(window, cx);
    let value = match id.find('.') {
        Some(dot) => value.child(div().child(id[..=dot].to_owned())).child(div().child(id[dot + 1..].to_owned())),
        None => value.child(id.to_owned()),
    };
    v_flex().gap(Space::XSmall).child(label).child(value)
}

pub(super) fn client_label(name: &str, servers: usize, id: &str, window: &Window, cx: &App) -> Div {
    let count = match servers {
        0 => hint("Unused", window, cx),
        1 => hint("1 server", window, cx),
        n => hint(format!("{n} servers"), window, cx),
    };
    let title = h_flex().gap(Space::Small).child(div().emphasis().child(name.to_owned())).child(count);
    let id = id_preview(id, window, cx);
    v_flex().flex_1().min_w_0().gap(Space::XSmall).child(title).child(id)
}

pub(super) fn saved_secret(replace: Button, window: &Window, cx: &App) -> Div {
    let value = div().id("saved-secret").aria_label("Secret saved").child("••••••••••••");
    let secret = v_flex().gap(Space::XSmall).child(hint("Client secret", window, cx)).child(value);
    h_flex().justify_between().child(secret).child(replace)
}
