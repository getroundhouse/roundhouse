use std::sync::Arc;

use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, ParentElement as _, SharedString, Styled as _, TestSupportExt as _,
    Window, div,
};
use look::{Space, Typeset as _};
use protocol::model::{ToolServer, ToolSignInId};

use super::super::account_row::{self, Detail, Picture, Row};
use super::super::layout;
use super::super::lists::{list as rows_of, said_in_the_list};
use super::kept::Kept;
use super::{Drawing, server_menu, sign_in_cell, words};
use crate::tool_sign_in::SignInTo;

pub(super) fn list(drawing: &Drawing<'_>, project_sidebar: bool, window: &mut Window, cx: &mut App) -> Div {
    let mut header = header(drawing, window, cx);
    let page = layout::page(layout::FORM);
    if !drawing.kept.read(cx).supported() {
        return page.child(header).child(look::banner(look::BannerKind::Note)
            .child("Update this hub to add servers to a project. Updating removes servers added for every project and their saved keys and sign-ins."));
    }
    let mut servers = drawing.records.tool_servers_in(drawing.project).peekable();
    let drafts: Vec<_> = drawing
        .kept
        .read(cx)
        .rows(cx)
        .filter(|u| {
            matches!(u.to(), SignInTo::New(_)) || matches!(u.to(), SignInTo::Edited(_)) && u.stands().may_wait()
        })
        .map(|u| (u.to().server_id().clone(), u.id().clone()))
        .collect();
    let empty = servers.peek().is_none() && drafts.is_empty();
    if empty || !project_sidebar {
        let project = &drawing.project.name;
        let subtitle = if empty {
            format!("Add a server to give every workspace in {project} its tools.")
        } else {
            format!("Shared by all workspaces in {project}.")
        };
        header = header.child(
            div()
                .id("mcp-subtitle")
                .typeset(look::Type::Body, window)
                .text_color(look::colors(cx).text_muted)
                .child(subtitle)
                .test_support(),
        );
    }
    let page = page.child(header);
    let none = empty.then(|| said_in_the_list("mcp-none-added", "No servers added".into(), window, cx));
    let headings = account_row::headings(["Server", "Host", "Authentication"], drawing.columns, empty, window, cx);
    let icons = drawing.records.tool_server_icons(drawing.project);
    let mut list = rows_of(cx).children(none);
    for server in servers {
        if let Some((_, attempt)) = drafts.iter().find(|(id, _)| id == &server.id) {
            list = list.children(draft_row(drawing, attempt, window, cx));
            continue;
        }
        let artwork = icons.get(&server.id).cloned().unwrap_or_default();
        let mark = client_ui::ToolServerIcon::Saved(&server.url).draw(
            &format!("settings-{}", server.id),
            &artwork,
            window,
            cx,
        );
        list = list.child(server_row(drawing, server, mark, window, cx));
    }
    for (id, attempt) in drafts {
        if !drawing.project.has_tool_server(&id) {
            list = list.children(draft_row(drawing, &attempt, window, cx));
        }
    }
    page.child(v_flex().children(headings).child(list))
}

// An edit keeps its place. An add can appear in the records before the hub answers the browser callback.
fn draft_row(drawing: &Drawing<'_>, attempt: &ToolSignInId, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let under = drawing.kept.read(cx).rows(cx).find(|u| u.id() == attempt)?;
    let to = under.to();
    let id = to.server_id().clone();
    let name = to.name().to_string();
    let url = to.url();
    let marker = matches!(to, SignInTo::New(_)).then_some(account_row::Marker::Draft);
    let menu = sign_in_cell::pending_menu(drawing, under, &name);
    let detail = sign_in_cell::detail(drawing, under, None, window, cx);
    let icon = url.as_ref().map_or(client_ui::ToolServerIcon::Unknown, client_ui::ToolServerIcon::Saved);
    let mark = icon.draw(&format!("settings-{id}"), &Arc::default(), window, cx);
    let row = Row {
        id: format!("mcp-server-{id}").into(),
        picture: Picture::Artwork(Box::new(mark)),
        name,
        dim: false,
        marker,
        how: url.map(|url| url.host().to_string().into()),
        detail: Some(detail),
        menu: Some(menu),
        card: None,
        under: Vec::new(),
    };
    Some(account_row::record(row, drawing.columns, false, window, cx))
}

fn server_row(drawing: &Drawing<'_>, server: &ToolServer, mark: Div, window: &Window, cx: &App) -> AnyElement {
    let id = SharedString::from(format!("mcp-server-{}", server.id));
    let failed = drawing.kept.read(cx).failed(&server.id).map(|said| account_row::failed_line(&id, said, window, cx));
    let sign_in = drawing.kept.read(cx).rows(cx).find(|u| u.to().server_id() == &server.id);
    let menu = match sign_in {
        Some(under) if under.stands().may_wait() || matches!(under.to(), SignInTo::Edited(_)) => {
            sign_in_cell::pending_menu(drawing, under, server.name.as_str())
        }
        _ => server_menu::menu(drawing, server, cx),
    };
    let detail = match sign_in {
        Some(under) => Some(sign_in_cell::detail(drawing, under, Some(server), window, cx)),
        None => words::known_by(&server.auth).map(|(said, tone)| Detail::Beside(said.to_string(), tone)),
    };
    let shown = Row {
        id,
        picture: Picture::Artwork(Box::new(mark)),
        name: server.name.to_string(),
        dim: false,
        marker: None,
        how: Some(server.url.host().to_string().into()),
        detail,
        menu: Some(menu),
        card: None,
        under: failed.into_iter().collect(),
    };
    account_row::record(shown, drawing.columns, false, window, cx)
}

fn header(drawing: &Drawing<'_>, window: &Window, cx: &App) -> Div {
    let kept = drawing.kept.read(cx);
    let opening = drawing.kept.clone();
    let add = look::button("mcp-add", look::ButtonKind::Main, look::ControlSize::Regular, "Add server")
        .icon(IconName::Plus)
        .off(
            !drawing.can_ask(cx)
                || kept.form.is_some()
                || kept.signing_in.read(cx).blocking(&drawing.project.id).is_some(),
        )
        .on_click(move |_, window, cx| opening.update(cx, |kept: &mut Kept, cx| kept.open_add(window, cx)));
    let directory = (kept.has_oauth() && !kept.oauth.clients.is_empty()).then(|| {
        let open = drawing.act(Kept::directory);
        look::button("oauth-clients", look::ButtonKind::Outlined, look::ControlSize::Regular, "OAuth clients…")
            .off(!drawing.can_ask(cx))
            .on_click(move |_, window, cx| open(window, cx))
    });
    let actions = h_flex().gap(Space::Small).children(directory).child(add);
    v_flex().gap(Space::Small).child(layout::header("MCP servers", actions, window))
}
