use client_dial::PairedHub;
use client_ui::sidebar::ROW_PAD;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    Anchor, AnyElement, App, Context, Entity, Hsla, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
    div, px,
};
use look::{Hand as _, IconSizing as _, Shaped as _, Typeset};
use protocol::model::HubKey;

use super::{LIST_PAD, needing_a_look, row_icon};
use crate::app::{AppView, ConnectionFailure, HubSignal, Linking, StoppedHub, hubs, pairing, saved_hubs, share_hub};
use crate::names::{MACHINE, THIS_MACHINE};
use crate::sides::Side;

pub(crate) fn render(app: &AppView, window: &Window, cx: &mut Context<AppView>) -> impl IntoElement {
    let (name, icon) = selected(app);
    let colors = look::colors(cx);
    let background_attention: usize =
        hubs::other_views(cx.entity_id(), cx).iter().map(|other| needing_a_look(other.read(cx), cx)).sum();
    let (status_a11y, trailing) = switcher_trailing(app, background_attention, window, cx);
    let a11y =
        status_a11y.map_or_else(|| format!("Switch hub: {name}"), |detail| format!("Switch hub: {name}, {detail}"));
    let variant =
        ButtonCustomVariant::new(cx).color(colors.inset).hover(colors.raised_hover).active(colors.raised_pressed);
    div().w_full().mb(look::Space::XSmall).child(
        Button::new("hub-switcher")
            .accessibility_label(a11y)
            .hand()
            .custom(variant)
            .w_full()
            .h(look::ControlSize::Large.height(window))
            .px(ROW_PAD)
            .border(look::EDGE)
            .border_color(colors.control_edge)
            .corners(look::Corner::Control)
            .child(switcher_face(icon, name, trailing, window, cx))
            .dropdown_menu_with_anchor(Anchor::TopLeft, look::menu(choices(app, cx), window)),
    )
}

pub(crate) fn compact(app: &AppView, window: &Window, cx: &Context<AppView>) -> Option<impl IntoElement + use<>> {
    if Side::Left.shown(cx).is_some() {
        return None;
    }
    let (status, signal) = app.corner_status(cx)?;
    let (name, _) = selected(app);
    let icon = matches!(signal, HubSignal::Warning).then_some(Lucide::ServerOff);
    Some(
        client_ui::sidebar::compact_hub(format!("{name} · {status}"), icon, window, cx)
            .menu(Anchor::TopLeft, choices(app, cx)),
    )
}

pub(crate) fn standalone(app: &AppView, window: &Window, cx: &Context<AppView>) -> impl IntoElement {
    let (name, icon) = selected(app);
    let picker = look::button("hub-switcher", look::ButtonKind::Quiet, look::ControlSize::Large, name.to_owned())
        .accessibility_label(format!("Switch hub: {name}"))
        .icon(icon)
        .tooltip("Switch hub")
        .menu(Anchor::TopLeft, choices(app, cx))
        .indicator(Icon::new(Lucide::ChevronsUpDown).sized(look::IconSize::Small, window));
    div()
        .absolute()
        .top(look::BarSize::Regular.height(window) + look::Space::Small.size())
        .left(look::Space::Small)
        .child(picker)
}

fn selected(app: &AppView) -> (&str, Lucide) {
    match &app.hub.remote {
        Some(hub) => (hub.hub_name.as_str(), Lucide::Server),
        None => (THIS_MACHINE, Lucide::Laptop),
    }
}

fn choices(app: &AppView, cx: &Context<AppView>) -> impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + use<> {
    let selected = app.hub.remote.as_ref().map(|hub| hub.hub_key.clone());
    let saved = crate::settings::get(cx).hubs;
    let local_connected = if app.hub.remote.is_none() {
        app.is_connected()
    } else {
        hubs::local_view(cx)
            .filter(|local| local.entity_id() != cx.entity_id())
            .is_some_and(|local| local.read(cx).is_connected())
    };
    let menu_width = (Side::Left.width(cx) - LIST_PAD.size() * 2.0).max(px(180.0));
    move |menu, _, cx| hub_menu(menu.width(menu_width), selected.as_ref(), &saved, local_connected, cx)
}

fn switcher_face(
    icon: Lucide,
    name: &str,
    trailing: Option<AnyElement>,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let colors = look::colors(cx);
    h_flex()
        .w_full()
        .gap(look::Space::Small)
        .items_center()
        .child(row_icon(icon, colors.text_muted, window))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_left()
                .truncate()
                .typeset(look::Type::Body, window)
                .text_color(colors.text_muted)
                .child(name.to_string()),
        )
        .children(trailing)
        .child(Icon::new(Lucide::ChevronsUpDown).sized(look::IconSize::Regular, window).text_color(colors.text_faint))
}

fn switcher_trailing(
    app: &AppView,
    background_attention: usize,
    window: &Window,
    cx: &App,
) -> (Option<String>, Option<AnyElement>) {
    let colors = look::colors(cx);
    if let Some((label, signal)) = app.switcher_status(cx) {
        let detail = match signal {
            HubSignal::Working => h_flex()
                .flex_none()
                .gap(look::Space::XSmall)
                .child(look::task_ring(look::TaskRing::Running, cx))
                .child(inline_detail(label, colors.text_muted, window))
                .into_any_element(),
            HubSignal::Warning => inline_detail(label, colors.warning, window),
            HubSignal::Error => inline_detail(label, colors.error, window),
            HubSignal::Detail => inline_detail(label, colors.text_muted, window),
        };
        return (Some(label.into()), Some(detail));
    }
    if background_attention == 0 {
        return (None, None);
    }
    let says = attention_words(background_attention);
    let badge = look::count(look::CountKind::NeedsALook, background_attention)
        .said("hub-switcher-needs-a-look", says.clone())
        .into_any_element();
    (Some(says), Some(badge))
}

fn start_row(view: Entity<AppView>) -> look::MenuRow {
    client_ui::sidebar::start_hub().on_choose(move |_, cx| {
        view.update(cx, |app, cx| {
            if matches!(app.linking(), Linking::Stopped(stopped) if stopped.can_start()) {
                app.start_this_hub(cx);
            }
        });
    })
}

fn recovery(menu: look::Menu, selected: Option<&HubKey>, cx: &App) -> look::Menu {
    let Some(view) = hubs::view_of(selected, cx) else { return menu };
    let app = view.read(cx);
    let menu = match app.linking() {
        Linking::Ready => {
            let Some(reason) = app.workspace_warning(app.records(), cx) else { return menu };
            menu.label(reason)
        }
        Linking::Failed(ConnectionFailure::Unreachable) => menu.label("Retrying automatically"),
        Linking::Stopped(StoppedHub::Service(manager)) if !manager.starts_for_anyone() => {
            let command = manager.start_command();
            menu.label("Start in a terminal").row(look::menu_row("Copy start command").icon(Lucide::Copy).on_choose(
                move |_, cx| {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(command.clone()));
                },
            ))
        }
        Linking::Stopped(_) => return menu.row(start_row(view)).separator(),
        _ => return menu,
    };
    menu.row(client_ui::sidebar::retry_hub().on_choose(move |_, cx| view.update(cx, AppView::try_again))).separator()
}

fn inline_detail(text: &'static str, color: Hsla, window: &Window) -> AnyElement {
    div().flex_none().typeset(look::Type::Detail, window).text_color(color).child(text).into_any_element()
}

fn hub_menu(
    menu: look::Menu,
    selected: Option<&HubKey>,
    saved: &[PairedHub],
    local_connected: bool,
    cx: &App,
) -> look::Menu {
    let menu = recovery(menu, selected, cx);
    let local = hub_row(0, THIS_MACHINE, selected.is_none(), note_for(None, selected.is_none(), cx));
    let menu = menu.row(local.on_choose(|window, cx| hubs::select(None, window, cx)));
    let menu = if selected.is_some()
        && let Some(local) = hubs::local_view(cx)
        && matches!(local.read(cx).linking(), Linking::Stopped(stopped) if stopped.can_start())
    {
        menu.row(start_row(local))
    } else {
        menu
    };
    let menu = saved.iter().enumerate().fold(menu, |menu, (i, hub)| {
        let is_selected = selected == Some(&hub.hub_key);
        let note = note_for(Some(&hub.hub_key), is_selected, cx);
        let chosen = hub.clone();
        menu.row(
            hub_row(i + 1, hub.hub_name.clone(), is_selected, note)
                .on_choose(move |window, cx| saved_hubs::open(&chosen, window, cx)),
        )
    });
    let pair = format!("Pair a device with this {MACHINE}…");
    menu.separator()
        .row(look::menu_row(pair).icon(Lucide::QrCode).off(!local_connected).on_choose(share_hub::open))
        .row(look::menu_row("Connect another hub…").icon(Lucide::Plus).on_choose(pairing::open))
}

fn hub_row(
    index: usize,
    name: impl Into<SharedString>,
    chosen: bool,
    note: Option<(SharedString, look::NoteKind)>,
) -> look::MenuRow {
    let icon = if index == 0 { Lucide::Laptop } else { Lucide::Server };
    let row = look::menu_row(name).icon(icon);
    let row = if chosen { row.chosen(true) } else { row.key(Box::new(hubs::SwitchHub::At(index))) };
    match note {
        Some((note, kind)) => row.note(note, kind),
        None => row,
    }
}

fn note_for(hub: Option<&HubKey>, is_selected: bool, cx: &App) -> Option<(SharedString, look::NoteKind)> {
    if let Some(view) = hubs::view_of(hub, cx).as_ref().map(|v: &Entity<AppView>| v.read(cx)) {
        if let Some((label, signal)) = view.switcher_status(cx) {
            let kind = match signal {
                HubSignal::Error => look::NoteKind::Failure,
                HubSignal::Working | HubSignal::Warning | HubSignal::Detail => look::NoteKind::Detail,
            };
            return Some((label.into(), kind));
        }
        if !is_selected {
            let count = needing_a_look(view, cx);
            if count > 0 {
                return Some((count.to_string().into(), look::NoteKind::Count));
            }
        }
    }
    None
}

fn attention_words(count: usize) -> String {
    if count == 1 {
        "1 workspace needs a look on another hub".to_string()
    } else {
        format!("{count} workspaces need a look on other hubs")
    }
}
