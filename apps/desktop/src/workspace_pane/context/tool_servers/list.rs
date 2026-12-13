use client_core::tool_servers::{ChatToolServer, ChatToolServers, Offered, OwnToolServers, Stands, Tone};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{CardKind, IconSize, LineText, Lined as _, Region, RowSize, Space, Type, Typeset as _};

use super::super::card::surface;
use super::inspector::{Inspector, Open};
use super::plug::{MOST_HEIGHT, Offers};
use super::{icons, tools};

pub(super) fn servers(
    all: &ChatToolServers,
    offers: &Offers,
    state: &Entity<Inspector>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let line = LineText::new(window, cx);
    let list = v_flex()
        .id("mcp-listed")
        .max_h(MOST_HEIGHT)
        .overflow_y_scroll()
        .track_scroll(&state.read(cx).servers)
        .mx(-Space::Small.size())
        .px(Space::Small);
    let agent = match &all.own {
        OwnToolServers::Listed(servers) => Some(servers.as_slice()),
        OwnToolServers::NeverSaid => Some(&[][..]),
        OwnToolServers::NotKnown => None,
    };
    let parts = [
        ("Built in", "mcp-built-in", Some(all.built_in.as_slice())),
        ("Added in Roundhouse", "mcp-hubs", Some(all.hubs.as_slice())),
        (offers.from.as_str(), "mcp-own", agent),
    ];
    let mut list = list;
    let mut index = 0;
    for (title, id, rows) in parts {
        if rows.is_some_and(<[_]>::is_empty) {
            continue;
        }
        let mut heading =
            div().flex_none().typeset(Type::Detail, window).emphasis().text_color(look::colors(cx).text_muted);
        if index != 0 {
            heading = heading.line_over_on(CardKind::Over, cx).mt(Space::Medium).pt(Space::Medium);
        }
        list = list.child(heading.mb(Space::XSmall).min_w_0().truncate().child(title.to_owned()));
        index += 1;
        if let Some(rows) = rows {
            for (at, server) in rows.iter().enumerate() {
                let place = (format!("{id}-{at}").into(), index);
                list = list.child(row(place, server, offers, &line, state, window, cx));
                index += 1;
            }
        } else {
            list = list.child(div().text_color(look::colors(cx).text_faint).child("Server list not known yet"));
        }
    }
    surface(Region::ToolServersCard)
        .heading(look::card_heading("MCP servers").mark(IconName::Plug))
        .child(list.test_support())
        .into_any_element()
}

fn row(
    (id, index): (SharedString, usize),
    server: &ChatToolServer,
    offers: &Offers,
    line: &LineText,
    state: &Entity<Inspector>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let icon = icons::mark(server, offers, &id, window, cx);
    let name = line.body.set(div()).min_w_0().truncate().child(server.name.clone());
    let sign_in = server.stands.to_sign_in_to().map(|to| offers.sign_in(to, &server.name));
    let reload = server.reload.as_ref().map(|reload| (reload.offered, offers.reload(reload, &server.name, &id)));
    let words = status(&server.stands, line, cx);
    if !server.catalog.is_empty() {
        let button = look::list_row(id.clone(), RowSize::Small)
            .button(server.said())
            .child(icon)
            .child(name.flex_1())
            .children(words)
            .child(tools::arrow(window, cx));
        let button = Open::Server(server.id.clone()).on(index, button, state, window, cx);
        let open = div().flex_1().min_w_0().mx(-Space::Small.size()).child(button);
        return h_flex()
            .flex_none()
            .group(id)
            .child(open)
            .children(reload.map(|(_, button)| button))
            .into_any_element();
    }
    let mut body = h_flex().min_h(RowSize::Small.height(window)).gap(Space::Small).child(icon).child(name.flex_1());
    let below = match (sign_in, reload) {
        (Some(button), _) => {
            body = body.child(button);
            None
        }
        (None, Some((Offered::Plainly, button))) => {
            body = body.child(button);
            words
        }
        (None, reload) => {
            body = body.children(reload.map(|(_, button)| button)).children(words);
            server
                .stands
                .when_it_connects()
                .map(|when| line.detail.set(div()).flex_none().text_color(look::colors(cx).text_faint).child(when))
        }
    };
    if server.stands == Stands::NotConnected {
        body = body.text_color(look::colors(cx).text_faint);
    }
    let under = under(below, server.stands.why(), window, cx);
    v_flex()
        .flex_none()
        .id(id.clone())
        .role(Role::Label)
        .aria_label(server.said())
        .group(id)
        .child(body)
        .children(under)
        .test_support()
        .into_any_element()
}

fn status(stands: &Stands, line: &LineText, cx: &App) -> Option<Div> {
    let words = stands.words()?;
    let colors = look::colors(cx);
    let color = match stands.tone() {
        Tone::Plain => colors.text_faint,
        Tone::Coming => colors.text_muted,
        Tone::Problem => colors.warning,
    };
    Some(line.detail.set(div()).flex_none().text_color(color).child(words))
}

fn under(stands: Option<Div>, why: Option<&str>, window: &Window, cx: &App) -> Option<impl IntoElement> {
    if stands.is_none() && why.is_none() {
        return None;
    }
    let why = why.map(|why| if stands.is_some() { format!(". {why}") } else { why.to_string() });
    let why = why.map(|why| div().min_w_0().truncate().child(why));
    let line = h_flex()
        .id("mcp-why")
        .pl(IconSize::Large.size(window) + Space::Small.size())
        .typeset(Type::Detail, window)
        .text_color(look::colors(cx).text_faint);
    Some(line.children(stands).children(why).test_support())
}
