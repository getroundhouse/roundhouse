use std::rc::Rc;

use client_core::CommandStatus;
use client_ui::StatusBox;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{Anchor, AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div};
use look::{IconSizing as _, Lined as _, Typeset as _};

/// `None` for a setting that can't be read or changed just now, such as a hub's while it's out of reach.
type IsOn = Box<dyn Fn(&App) -> Option<bool>>;
type Set = Rc<dyn Fn(bool, &mut App)>;
type Chosen = Box<dyn Fn(&App) -> SharedString>;
type StatusBoxOf = Box<dyn Fn(&App) -> Option<StatusBox>>;
type Menu = Rc<dyn Fn(look::Menu, &mut Window, &mut App) -> look::Menu>;

pub(super) struct Setting {
    pub(super) name: &'static str,
    pub(super) does: &'static str,
    pub(super) control: Control,
    pub(super) status_box: Option<StatusBoxOf>,
}

pub(super) enum Control {
    HubSwitch(Option<super::hub_lists::Preference>),
    TitleTiming { updates: bool, preference: Option<super::hub_lists::Preference> },
    Switch { is_on: IsOn, set: Set },
    Choice { id: &'static str, chosen: Chosen, menu: Menu },
    Microphone,
    Permission(crate::permissions::Permission),
    AgentPermission(super::permission_row::ForAgents),
    Relays { other_relays: bool },
    PublicAddress(super::roundhouse_link::PublicAddress),
}

impl Control {
    pub(super) fn ask_first(
        id: &'static str,
        of: fn(&crate::settings::Settings) -> client_core::this_device::Choice,
        set: fn(&mut crate::settings::Settings, client_core::this_device::Choice),
    ) -> Self {
        let menu = move |mut menu: look::Menu, _: &mut Window, cx: &mut App| {
            let chosen = of(&crate::settings::get(cx));
            for choice in client_core::this_device::Choice::ALL {
                let item = look::menu_row(choice.label()).chosen(choice == chosen);
                menu = menu
                    .row(item.on_choose(move |_, cx| crate::settings::change(cx, |settings| set(settings, choice))));
            }
            menu
        };
        Self::Choice {
            id,
            chosen: Box::new(move |cx| of(&crate::settings::get(cx)).label().into()),
            menu: Rc::new(menu),
        }
    }
}

pub(super) fn select(id: &'static str, label: impl Into<SharedString>) -> look::Button {
    look::button(id, look::ButtonKind::Outlined, look::ControlSize::Regular, label)
}

pub(super) fn row(setting: &Setting, window: &mut Window, cx: &mut App) -> AnyElement {
    let control = match &setting.control {
        Control::TitleTiming { updates, preference } => {
            let status = preference.as_ref().map(|p| p.save.status(cx));
            let select = |on| {
                let save = preference.clone();
                move |_: &mut Window, cx: &mut App| {
                    if let Some(p) = &save
                        && p.on != on
                        && !p.save.status(cx).is_waiting()
                    {
                        p.set(on, cx);
                    }
                }
            };
            let choices = look::switch(look::SwitchKind::Tracked)
                .words("first-prompt", "First prompt only", !updates, select(false))
                .words("keep-up-to-date", "Keep up to date", *updates, select(true))
                .off(preference.as_ref().is_none_or(|p| p.stale) || status.is_some_and(CommandStatus::is_waiting));
            let error = status.and_then(|s| refused(setting.name, s));
            return self::setting(setting.name, setting.does, choices, window, cx).children(error).into_any_element();
        }
        Control::HubSwitch(preference) => {
            return hub_switch(setting, preference.as_ref(), window, cx).into_any_element();
        }
        Control::Switch { is_on, set } => {
            // One that can't be read or changed just now shows off and can't be flipped.
            let on = is_on(cx);
            let set = set.clone();
            look::toggle(setting.name, on.unwrap_or(false))
                .accessibility_label(setting.name)
                .off(on.is_none())
                .on_flip(move |on: &bool, _, cx: &mut App| set(*on, cx))
                .into_any_element()
        }
        Control::Choice { id, chosen, menu } => {
            let menu = menu.clone();
            let chosen = chosen(cx);
            let named = format!("{}: {chosen}", setting.name);
            select(id, chosen)
                .accessibility_label(named)
                .menu(Anchor::TopRight, move |popup, window, cx| menu(popup, window, cx))
                .into_any_element()
        }
        Control::Microphone => return super::dictation_row::microphone_row(setting, window, cx),
        Control::Permission(permission) => return super::permission_row::of_the_app(setting, *permission, window, cx),
        Control::AgentPermission(row) => return super::permission_row::for_agents(setting, row, window, cx),
        Control::Relays { other_relays } => {
            return super::roundhouse_link::relays(setting, *other_relays, window, cx);
        }
        Control::PublicAddress(row) => return super::roundhouse_link::public_address(setting, row, window, cx),
    };
    let status = setting.status_box.as_ref().and_then(|of| of(cx)).map(|status| status.draw(window, cx));
    self::setting(setting.name, setting.does, control, window, cx).children(status).into_any_element()
}

pub(super) fn hub_switch(
    setting: &Setting,
    preference: Option<&super::hub_lists::Preference>,
    window: &Window,
    cx: &App,
) -> gpui_kit::Div {
    let status = preference.map(|p| p.save.status(cx));
    let toggle = look::toggle(setting.name, preference.is_some_and(|p| p.on))
        .accessibility_label(setting.name)
        .off(preference.is_none_or(|p| p.stale) || status.is_some_and(CommandStatus::is_waiting));
    let toggle = if let Some(preference) = preference.cloned() {
        toggle.on_flip(move |on, _, cx| preference.set(*on, cx))
    } else {
        toggle
    };
    let refused = status.and_then(|status| refused(setting.name, status));
    self::setting(setting.name, setting.does, toggle, window, cx).children(refused)
}

pub(super) fn refused(what: &str, status: &CommandStatus) -> Option<look::Banner> {
    let why = status.failure()?;
    Some(look::banner(look::BannerKind::Error).id(format!("refused-{what}")).child(why.to_owned()))
}

pub(super) fn small(words: impl Into<SharedString>, window: &Window, cx: &App) -> gpui_kit::Div {
    div().typeset(look::Type::Detail, window).text_color(look::colors(cx).text_muted).child(words.into())
}

/// Why what it's beside doesn't work or wasn't done.
pub(super) fn problem(why: impl Into<SharedString>, window: &Window, cx: &App) -> gpui_kit::Div {
    let icon = Icon::new(Lucide::TriangleAlert).sized(look::IconSize::Regular, window);
    let icon = icon.flex_none().text_color(look::colors(cx).warning);
    // As tall as a line, so it stays beside the first when the words wrap.
    let line = look::ControlSize::Small.height(window);
    h_flex()
        .items_start()
        .gap(look::Space::Small)
        .child(h_flex().h(line).child(icon))
        .child(v_flex().flex_1().min_w_0().min_h(line).justify_center().child(why.into()))
}

pub(super) fn setting(
    label: impl Into<SharedString>,
    note: impl Into<String>,
    control: impl IntoElement,
    window: &Window,
    cx: &App,
) -> gpui_kit::Div {
    preference(label.into(), note.into(), control, false, window, cx)
}

pub(super) fn preference(
    label: SharedString,
    note: String,
    control: impl IntoElement,
    problem: bool,
    window: &Window,
    cx: &App,
) -> gpui_kit::Div {
    let colors = look::colors(cx);
    let ink = if problem { colors.error } else { colors.text_muted };
    let text = v_flex().flex_1().min_w_0().gap(look::Space::XSmall).child(div().emphasis().child(label)).children(
        (!note.is_empty())
            .then(|| div().max_w(super::layout::HELP).typeset(look::Type::Detail, window).text_color(ink).child(note)),
    );
    v_flex()
        .w_full()
        .gap(look::Space::Medium)
        .py(look::Space::Large)
        .line_under(cx)
        .child(h_flex().gap(look::Space::Large).child(text).child(div().flex_none().child(control)))
}
