//! The approval page can be on a different host from the MCP server.

use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::{Button, ButtonKind, ControlSize, Menu, Side, Space, Type, Typeset as _};

use crate::recovery::{Recovery, warning};

pub fn reopen(
    host: &str,
    size: ControlSize,
    window: &Window,
    cx: &App,
    open: impl Fn(&mut App) + 'static,
) -> gpui_kit::AnyElement {
    let action = format!("Reopen approval at {host}");
    look::pending_action("mcp-open-page", size, "Waiting for approval", IconName::ArrowUpRight, window, cx)
        .stands_out(&[Side::Left])
        .accessibility_label(format!("Waiting for approval. {action}"))
        .on_click(move |_, _, cx| open(cx))
        .with_focus_tooltip("mcp-approval-host", action)
        .into_any_element()
}

/// Only for an expired request. An RPC timeout or disconnect doesn't establish that approval expired.
pub fn retry(name: &str, size: ControlSize, window: &Window, cx: &App) -> Button {
    let action = format!("Start a new sign-in for {name}");
    look::pending_action("mcp-try-again", size, "Sign-in timed out", IconName::RotateCcw, window, cx)
        .stands_out(&[Side::Left])
        .accessibility_label(format!("Sign-in timed out. {action}"))
        .tooltip(action)
}

pub fn details(name: &str, window: &Window, cx: &App) -> Button {
    look::glyph_button("mcp-sign-in-details", ButtonKind::Borderless, ControlSize::Small, warning(window, cx))
        .accessibility_label(format!("Sign-in failed for {name}. Show details"))
        .tooltip("Show sign-in details")
}

pub fn with_warning(
    label: &'static str,
    size: ControlSize,
    details: impl IntoElement,
    window: &Window,
    cx: &App,
) -> gpui_kit::AnyElement {
    let text = if size == ControlSize::Regular { Type::Body } else { Type::Detail };
    let words = div()
        .id("mcp-auth-status")
        .role(Role::Label)
        .aria_label(label)
        .typeset(text, window)
        .text_color(look::colors(cx).text_muted)
        .child(label)
        .test_support();
    h_flex().gap(Space::XSmall).child(words).child(details).into_any_element()
}

pub fn explanation(id: &'static str, why: String, window: &Window, cx: &App) -> impl IntoElement + use<> {
    let line = h_flex()
        .items_start()
        .gap(Space::Small)
        .typeset(Type::Body, window)
        .text_color(look::colors(cx).text)
        .child(div().flex_none().pt(Space::XSmall).child(warning(window, cx)))
        .child(div().min_w_0().flex_1().child(why.clone()));
    div().id(id).role(Role::Status).aria_label(why).child(line).test_support()
}

#[derive(Clone, Copy)]
pub enum Setup {
    Add,
    Edit,
}

impl Setup {
    pub fn discard(self) -> &'static str {
        match self {
            Self::Add => "Discard setup",
            Self::Edit => "Discard changes",
        }
    }
}

pub fn pending_menu(
    menu: Menu,
    host: Option<&str>,
    back_to_setup: bool,
    cancel: impl Fn(&mut Window, &mut App) + 'static,
) -> Menu {
    let menu = if let Some(host) = host { menu.label(host.to_owned()).separator() } else { menu };
    let label = if back_to_setup { "Back to setup" } else { "Cancel sign-in" };
    menu.row(look::menu_row(label).on_choose(cancel))
}

pub fn discard(setup: Setup, discard: impl Fn(&mut Window, &mut App) + 'static) -> look::MenuRow {
    look::menu_row(setup.discard()).on_choose(discard)
}

#[derive(Clone, Copy)]
pub enum Action {
    Retry,
    Review,
    Edit,
    Permissions,
}

impl Action {
    pub fn button(self) -> Button {
        let (id, label) = match self {
            Self::Retry => ("mcp-try-again", "Try again"),
            Self::Review => ("mcp-review", "Review settings…"),
            Self::Edit => ("mcp-edit", "Edit server…"),
            Self::Permissions => ("mcp-edit-permissions", "Edit permissions…"),
        };
        look::button(id, ButtonKind::Outlined, ControlSize::Small, label)
    }
}

pub fn dismiss(setup: Option<Setup>) -> Button {
    let label = match setup {
        Some(Setup::Edit) => Setup::Edit.discard(),
        Some(Setup::Add) => "Close",
        None => "Dismiss",
    };
    look::button("mcp-dismiss", ButtonKind::Quiet, ControlSize::Small, label)
}

pub fn recovery(
    reason: impl Into<gpui_kit::SharedString>,
    advice: impl Into<gpui_kit::SharedString>,
    dismiss: Button,
    action: Button,
) -> impl IntoElement {
    Recovery { id: "mcp-sign-in-reason", reason: reason.into(), advice: advice.into(), dismiss, action }
}
