//! A permission's row says how it stands and, until it's allowed, where to allow it.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{IconSizing as _, Typeset as _};

use super::Setting;
use super::copyable::copyable;
use crate::permissions::{self, AgentPermission, ListedApp, Permission, Standing, WhereToGo};

const OPEN: &str = "Open System Settings";

pub(super) struct ForAgents {
    pub(super) permission: AgentPermission,
    /// `None` for one macOS says nothing of, and until the hub has answered.
    pub(super) standing: Option<Standing>,
    pub(super) where_to_go: Option<WhereToGo>,
    /// The app to allow in this Mac's System Settings. `None` for another Mac's hub.
    pub(super) opens: Option<ListedApp>,
}

/// Nothing beside it until the app has first read how they stand, which it does as the window opens.
pub(super) fn of_the_app(setting: &Setting, permission: Permission, window: &Window, cx: &App) -> AnyElement {
    let standing = permissions::standing(permission, cx);
    let words = match standing {
        Some(Standing::NotAsked) => Some("Allow…"),
        Some(Standing::Off) => Some(OPEN),
        Some(Standing::Allowed | Standing::Unknown) | None => None,
    };
    let fix = words.map(|words| {
        button(permission.id(), words, setting.name).on_click(move |_, _, cx| permissions::fix(permission, cx))
    });
    let where_to_go =
        (standing == Some(Standing::Off)).then(|| WhereToGo { says: permission.where_to_go(), enter: None });
    row(setting, permission.id(), standing, fix, where_to_go.as_ref(), window, cx)
}

pub(super) fn for_agents(setting: &Setting, row: &ForAgents, window: &Window, cx: &App) -> AnyElement {
    let ForAgents { permission, standing, ref where_to_go, opens } = *row;
    let allowed = standing == Some(Standing::Allowed);
    let fix = opens.filter(|_| !allowed).map(|app| {
        button(permission.id(), OPEN, setting.name)
            .on_click(move |_, _, cx| permissions::open_for_agents(permission, app, cx))
    });
    let where_to_go = where_to_go.as_ref().filter(|_| !allowed);
    self::row(setting, permission.id(), standing, fix, where_to_go, window, cx)
}

fn row(
    setting: &Setting,
    id: &'static str,
    standing: Option<Standing>,
    fix: Option<look::Button>,
    where_to_go: Option<&WhereToGo>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let said = standing.map(|standing| said(id, standing, window, cx));
    let control = h_flex().items_center().gap(look::Space::Large).children(said).children(fix);
    let words = where_to_go.map(|where_to_go| {
        let words = SharedString::from(where_to_go.says.clone());
        div()
            .id(SharedString::from(format!("settings-permission-{id}-where")))
            .role(Role::Label)
            .aria_label(words.clone())
            .typeset(look::Type::Detail, window)
            .text_color(look::colors(cx).text_muted)
            .child(words)
            .test_support()
    });
    let path = where_to_go.and_then(|where_to_go| where_to_go.enter).map(|path| {
        let copy = look::copy_button(format!("settings-permission-{id}-copy"), path, "Copy path", window, cx);
        copyable(cx).self_start().typeset_code(window, cx).child(div().min_w_0().truncate().child(path)).child(copy)
    });
    super::rows::setting(setting.name, setting.does, control, window, cx)
        .children(words)
        .children(path)
        .into_any_element()
}

/// Said as one label, since a screen reader can't see the colour.
fn said(id: &'static str, standing: Standing, window: &Window, cx: &App) -> impl IntoElement + use<> {
    let colors = look::colors(cx);
    let (icon, words, color) = match standing {
        Standing::Allowed => (Some(Lucide::Check), "Allowed", colors.text_muted),
        Standing::NotAsked => (None, "Not asked yet", colors.text_faint),
        Standing::Off => (Some(Lucide::TriangleAlert), "Off", colors.warning),
        Standing::Unknown => (None, "Can't tell", colors.text_faint),
    };
    h_flex()
        .id(SharedString::from(format!("settings-permission-{id}-says")))
        .role(Role::Label)
        .aria_label(SharedString::from(words))
        .flex_none()
        .gap(look::Space::Small)
        .text_color(color)
        .children(icon.map(|icon| Icon::new(icon).sized(look::IconSize::Regular, window)))
        .child(words)
        .test_support()
}

fn button(id: &'static str, words: &'static str, name: &'static str) -> look::Button {
    let id = format!("settings-permission-{id}");
    look::button(id, look::ButtonKind::Outlined, look::ControlSize::Regular, words)
        .accessibility_label(format!("{words} {name}"))
}
