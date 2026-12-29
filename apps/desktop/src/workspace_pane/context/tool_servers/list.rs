use client_core::tool_servers::{ChatToolServer, ChatToolServers, Offered, OwnToolServers, SignInStands, Stands, Tone};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{
    ButtonKind, CardKind, ControlSize, IconSize, LineText, Lined as _, Region, RowSize, Side, Space, Type, Typeset as _,
};

use super::super::card::surface;
use super::inspector::{Inspector, Open};
use super::plug::{MOST_HEIGHT, Offers, ReloadAt};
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
    let from = format!("From {}", offers.agent_name.as_deref().unwrap_or("the agent"));
    let parts = [
        ("Built in", "mcp-built-in", Some(all.built_in.as_slice())),
        ("Added in Roundhouse", "mcp-hubs", Some(all.hubs.as_slice())),
        (from.as_str(), "mcp-own", agent),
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
    let words = status(&server.stands, line, cx);
    if !server.catalog.is_empty() {
        let button = look::list_row(id.clone(), RowSize::Small)
            .button(server.said())
            .child(icon)
            .child(name.flex_1())
            .children(words)
            .child(tools::arrow(window, cx));
        let button = Open::Server(server.id.clone()).on(index, button, state, window, cx);
        return div().flex_none().mx(-Space::Small.size()).child(button).into_any_element();
    }
    let mut body = h_flex().min_h(RowSize::Small.height(window)).gap(Space::Small).child(icon).child(name.flex_1());
    if let Some(to) = server.stands.to_sign_in_to() {
        let focus = Open::Server(server.id.clone()).focus(index, state, window, cx);
        body = body.child(offers.sign_in(to, &server.name, cx).track_focus(&focus));
    } else if let Stands::NeedsSignIn { sign_in: Some(SignInStands::UnderWay { id, can_reopen }), .. } = &server.stands
    {
        let focus = Open::Server(server.id.clone()).focus(index, state, window, cx);
        let (reopen, cancel) = offers.signing_in(id, *can_reopen, &server.name);
        body = body.children(words).children(reopen).child(cancel.track_focus(&focus));
    } else if let Some(reload) = &server.reload {
        let button = offers.reload(reload, &server.name, ReloadAt::Row(id.clone()));
        body = match reload.offered {
            Offered::Reload => body.child(button).children(words),
            Offered::ConnectNow | Offered::Retry => body.children(words).child(button),
        };
    } else {
        body = body.children(words);
        if server.stands == Stands::Starting {
            body = body.child(
                look::icon_button("mcp-connecting", ButtonKind::Quiet, ControlSize::Small, IconName::RotateCw)
                    .stands_out(&[Side::Left, Side::Right])
                    .accessibility_label(format!("Connecting to {}", server.name))
                    .waiting(true),
            );
        }
    }
    let under = server.stands.why().map(|why| {
        div()
            .id("mcp-why")
            .pl(IconSize::Large.size(window) + Space::Small.size())
            .typeset(Type::Detail, window)
            .text_color(look::colors(cx).text_faint)
            .truncate()
            .child(why.to_owned())
            .test_support()
    });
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
