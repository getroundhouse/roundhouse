use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, ParentElement as _, SharedString, Styled as _, TestSupportExt as _,
    Window, div,
};
use look::{Space, Typeset as _};
use protocol::model::ToolServer;

use super::super::account_row::{self, Detail, Picture, Row};
use super::super::layout;
use super::super::lists::{list as rows_of, said_in_the_list};
use super::kept::Kept;
use super::{Drawing, server_menu, sign_in_panel, words};

pub(super) fn list(drawing: &Drawing<'_>, project_sidebar: bool, window: &mut Window, cx: &mut App) -> Div {
    let kept = drawing.kept.read(cx);
    let opening = drawing.kept.clone();
    let add = look::button("mcp-add", look::ButtonKind::Main, look::ControlSize::Regular, "Add server")
        .icon(IconName::Plus)
        .off(!drawing.can_ask(cx) || kept.form.is_some() || kept.signing_in_here(cx).is_some())
        .on_click(move |_, window, cx| opening.update(cx, |kept: &mut Kept, cx| kept.open_add(window, cx)));
    let directory = (kept.has_oauth() && !kept.oauth.clients.is_empty()).then(|| {
        let open = drawing.act(Kept::directory);
        look::button("oauth-clients", look::ButtonKind::Outlined, look::ControlSize::Regular, "OAuth clients…")
            .off(!drawing.can_ask(cx))
            .on_click(move |_, window, cx| open(window, cx))
    });
    let actions = h_flex().gap(Space::Small).children(directory).child(add);
    let mut header = v_flex().gap(Space::Small).child(layout::header("MCP servers", actions, window));
    let page = layout::page(layout::FORM);
    if !kept.supported() {
        return page.child(header).child(look::banner(look::BannerKind::Note)
            .child("Update this hub to add servers to a project. Updating removes servers added for every project and their saved keys and sign-ins."));
    }
    let mut servers = drawing.records.tool_servers_in(drawing.project).peekable();
    let empty = servers.peek().is_none();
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
    let mut page = page.child(header);
    if let Some(under_way) = kept.signing_in_here(cx) {
        page = page.child(sign_in_panel::sign_in(drawing, under_way, cx));
    }
    let none = empty.then(|| said_in_the_list("mcp-none-added", "No servers added".into(), window, cx));
    let headings = account_row::headings(["Server", "Host", "Authentication"], drawing.columns, empty, window, cx);
    let icons = drawing.records.tool_server_icons(drawing.project);
    let mut list = rows_of(cx).children(none);
    for server in servers {
        let artwork = icons.get(&server.id).cloned().unwrap_or_default();
        let mark = client_ui::ToolServerIcon::Saved(&server.url).draw(
            &format!("settings-{}", server.id),
            &artwork,
            window,
            cx,
        );
        list = list.child(server_row(drawing, server, mark, window, cx));
    }
    page.child(v_flex().children(headings).child(list))
}

fn server_row(drawing: &Drawing<'_>, server: &ToolServer, mark: Div, window: &Window, cx: &App) -> AnyElement {
    let id = SharedString::from(format!("mcp-server-{}", server.id));
    let failed = drawing.kept.read(cx).failed(&server.id).map(|said| account_row::failed_line(&id, said, window, cx));
    let shown = Row {
        id,
        picture: Picture::Artwork(Box::new(mark)),
        name: server.name.to_string(),
        dim: false,
        default: false,
        how: Some(server.url.host().to_string().into()),
        detail: words::known_by(&server.auth).map(|(said, tone)| Detail::Beside(said.to_string(), tone)),
        menu: Some(server_menu::menu(drawing, server, cx)),
        card: None,
        under: failed.into_iter().collect(),
    };
    account_row::record(shown, drawing.columns, false, window, cx)
}
