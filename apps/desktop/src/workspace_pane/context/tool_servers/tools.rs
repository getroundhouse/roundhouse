use client_core::calls::count;
use client_core::tool_servers::ChatToolServer;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{CardKind, IconSize, IconSizing as _, Lined as _, Region, RowSize, Space, Type, Typeset as _};
use protocol::capability::setup::{ServerTool, ToolInput};

use super::super::card::surface;
use super::icons;
use super::inspector::{Inspector, Open};
use super::plug::{MOST_HEIGHT, Offers};

pub(super) fn arrow(window: &Window, cx: &App) -> impl IntoElement {
    Icon::new(IconName::ChevronRight).sized(IconSize::Small, window).text_color(look::colors(cx).text_faint).flex_none()
}

pub(super) fn list(
    server: &ChatToolServer,
    back: look::Button,
    offers: &Offers,
    state: &Entity<Inspector>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let total = count(server.catalog.len(), "tool", "tools");
    let heading = h_flex()
        .gap(Space::Small)
        .child(icons::mark(server, offers, "mcp-tool-header", window, cx))
        .child(div().flex_1().min_w_0().truncate().emphasis().child(server.name.clone()))
        .child(div().flex_none().typeset(Type::Detail, window).text_color(look::colors(cx).text_faint).child(total));
    let height = (RowSize::Large.height(window) * 8.0).min(MOST_HEIGHT);
    let list = v_flex()
        .id("mcp-tools")
        .max_h(height)
        .overflow_y_scroll()
        .track_scroll(&state.read(cx).tools)
        .mx(-Space::Small.size())
        .px(Space::Small)
        .children(server.catalog.iter().enumerate().map(|(at, tool)| row(at, tool, state, window, cx)));
    surface(Region::ToolServersCard)
        .child(h_flex().child(back))
        .child(heading)
        .child(list.test_support())
        .into_any_element()
}

pub(super) fn has_details(tool: &ServerTool) -> bool {
    !tool.inputs.is_empty() || tool.description.as_ref().is_some_and(|text| !text.trim().is_empty())
}

fn row(at: usize, tool: &ServerTool, state: &Entity<Inspector>, window: &Window, cx: &mut App) -> Div {
    let name = div().typeset_code(window, cx).min_w_0().truncate().child(tool.name.clone());
    let summary = tool.description.as_deref().and_then(|text| text.lines().map(str::trim).find(|s| !s.is_empty()));
    if !has_details(tool) {
        return h_flex().flex_none().h(RowSize::Small.height(window)).child(name.flex_1());
    }
    let height = if summary.is_some() { RowSize::Large } else { RowSize::Small };
    let description = summary.map(|text| {
        div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).truncate().child(text.to_owned())
    });
    let id = SharedString::from(format!("mcp-tool-{at}"));
    let label = summary.map_or_else(|| tool.name.clone(), |text| format!("{}, {text}", tool.name));
    let row = look::list_row(id, height)
        .button(label)
        .child(v_flex().flex_1().min_w_0().child(name).children(description))
        .child(arrow(window, cx));
    let row = Open::Tool(tool.name.clone()).on(at, row, state, window, cx);
    div().flex_none().mx(-Space::Small.size()).child(row)
}

pub(super) fn details(tool: &ServerTool, back: look::Button, window: &Window, cx: &App) -> AnyElement {
    let title = div().typeset_code(window, cx).emphasis().child(tool.name.clone());
    let muted = look::colors(cx).text_muted;
    let description = tool.description.as_ref().map(|text| div().flex_none().text_color(muted).child(text.clone()));
    let mut about = v_flex().gap(Space::Medium).children(description);
    if !tool.inputs.is_empty() {
        let label = div().typeset(Type::Detail, window).emphasis().text_color(muted).child("Inputs");
        let mut inputs = v_flex().flex_none().gap(Space::Small).child(label);
        if tool.description.is_some() {
            inputs = inputs.line_over_on(CardKind::Over, cx).pt(Space::Medium);
        }
        about = about.child(inputs.children(tool.inputs.iter().map(|field| input(field, window, cx))));
    }
    let about = about.id("mcp-about").max_h(MOST_HEIGHT).overflow_y_scroll();
    surface(Region::ToolServersCard)
        .child(h_flex().child(back))
        .child(title)
        .child(about.test_support())
        .into_any_element()
}

fn input(field: &ToolInput, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let requirement = if field.required { "Required" } else { "Optional" };
    let kind = if let Some(kind) = &field.kind {
        let mut label = format!("{kind} · {requirement}");
        if let Some(first) = label.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        label
    } else {
        requirement.to_string()
    };
    let row = h_flex()
        .justify_between()
        .gap(Space::Small)
        .child(div().min_w_0().typeset_code(window, cx).child(field.name.clone()))
        .child(div().min_w_0().typeset(Type::Detail, window).text_color(colors.text_faint).child(kind));
    let explanation = field
        .description
        .as_ref()
        .map(|text| div().typeset(Type::Detail, window).text_color(colors.text_muted).child(text.clone()));
    v_flex().child(row).children(explanation)
}
