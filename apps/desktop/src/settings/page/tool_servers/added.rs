use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, v_flex};
use gpui_kit::{AnyElement, App, Div, ParentElement as _, SharedString, Styled as _, Window};
use look::Typeset as _;
use protocol::model::ToolServer;

use super::super::account_row::{self, Detail, Picture, Row};
use super::super::layout;
use super::super::lists::{list as rows_of, said_in_the_list};
use super::kept::Kept;
use super::servers_page::COLUMNS;
use super::{Drawing, panels, server_menu, words};

pub(super) fn list(drawing: &Drawing<'_>, window: &Window, cx: &App) -> Div {
    let kept = drawing.kept.read(cx);
    let opening = drawing.kept.clone();
    let add = look::button("mcp-add", look::ButtonKind::Main, look::ControlSize::Regular, "Add server")
        .icon(IconName::Plus)
        .off(!drawing.can_ask(cx) || kept.panel.is_some())
        .on_click(move |_, window, cx| opening.update(cx, |kept: &mut Kept, cx| kept.open_add(window, cx)));
    let servers = drawing.records.tool_servers();
    let panel = kept.panel.as_ref().map(|panel| panels::draw(drawing, panel, window, cx));
    let none = (drawing.arrived() && servers.is_empty())
        .then(|| said_in_the_list("mcp-none-added", words::NONE_ADDED.into(), window, cx));
    let rows = servers.iter().map(|server| server_row(drawing, server, window, cx));
    let headings = (!servers.is_empty() && !drawing.layout.compact)
        .then(|| account_row::headings(["Server", "Host", "Authentication"], COLUMNS, window, cx));
    let list = v_flex().children(headings).child(rows_of(cx).children(none).children(rows));
    let header = v_flex().gap(look::Space::Small).child(layout::header("MCP servers", add, window)).child(
        gpui_kit::div()
            .max_w(layout::HELP)
            .typeset(look::Type::Detail, window)
            .text_color(look::colors(cx).text_muted)
            .child(words::ADDED_SAYS),
    );
    layout::page(layout::RECORDS).child(header).child(drawing.layout.show(list, panel, cx))
}

fn server_row(drawing: &Drawing<'_>, server: &ToolServer, window: &Window, cx: &App) -> AnyElement {
    let id = SharedString::from(format!("mcp-server-{}", server.id));
    let failed = drawing.kept.read(cx).failed(&server.id).map(|said| account_row::failed_line(&id, said, window, cx));
    let selected = drawing.kept.read(cx).editing(cx) == Some(&server.id);
    let shown = Row {
        id,
        picture: Picture::Mark(Lucide::Plug),
        name: server.name.to_string(),
        dim: false,
        default: false,
        how: Some(server.url.host().to_string().into()),
        detail: words::known_by(&server.auth).map(|(said, tone)| Detail::Said(said.to_string(), tone)),
        menu: Some(server_menu::menu(drawing, server, cx)),
        card: None,
        under: failed.into_iter().collect(),
    };
    account_row::record(shown, COLUMNS, drawing.layout.compact, selected, window, cx)
}
