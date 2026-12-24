use std::rc::Rc;
use std::time::SystemTime;

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    Anchor, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{
    ButtonKind, CardKind, CardWidth, ControlSize, IconSize, IconSizing as _, NoteKind, Space, Type, Typeset as _,
};
use protocol::client::HubStart;
use protocol::client::updates::Channel as WireChannel;
use update_feed::Channel;

use super::super::hub_lists::Preference;
use super::super::redraw::RedrawAt;
use super::super::{Body, Control, Page, PageId, Setting, Within, layout, rows};
use super::service;
use crate::app::ServiceUpdate;
use crate::updates::{self, Download, OwnUpdate, Said};

type Restart = Rc<dyn Fn(&mut Window, &mut App)>;
type Update = Rc<dyn Fn(&mut App)>;

#[derive(Clone)]
pub(crate) struct Releases {
    pub(crate) app: &'static str,
    pub(crate) local_start: Option<HubStart>,
    pub(crate) hub_version: Option<String>,
    pub(crate) service: Option<ServiceUpdate>,
    pub(crate) restart: Restart,
    pub(crate) update: Update,
}

impl Releases {
    pub(super) fn channel(&self) -> Option<Channel> {
        match self.service.as_ref()?.status.channel? {
            WireChannel::Edge => Some(Channel::Edge),
            WireChannel::Stable => Some(Channel::Stable),
            WireChannel::Unknown => None,
        }
    }
}

pub(in super::super) fn app(releases: &Releases) -> Page {
    let version = releases.app;
    let restart = releases.restart.clone();
    let draw = Box::new(move |_: &Within| Device { version, restart: restart.clone() }.into_any_element());
    let about = "Release channel Stable Edge version check for updates restart";
    Page { id: PageId::Updates, name: "Updates".into(), icon: Glyph::RefreshCw, body: Body::Own { about, draw } }
}

pub(in super::super) fn hub(releases: &Releases, automatic: Option<Preference>) -> Option<Page> {
    if releases.local_start == Some(HubStart::OnDemand) {
        return None;
    }
    let automatic = automatic.map(|setting| {
        Rc::new(Setting {
            name: "Update automatically",
            does: "Update when nobody is using this hub. Agents keep working.",
            control: Control::HubSwitch(Some(setting)),
            status_box: None,
        })
    });
    let about = if automatic.is_some() || releases.channel().is_some() {
        "Hub version release channel Stable Edge check for updates update automatically"
    } else {
        "Hub version"
    };
    let releases = releases.clone();
    let draw = Box::new(move |within: &Within| {
        service::Page {
            releases: releases.clone(),
            name: within.hub_name.clone(),
            settings: within.chosen.entity_id(),
            api: within.updates.clone(),
            automatic: automatic.clone(),
        }
        .into_any_element()
    });
    Some(Page {
        id: PageId::HubUpdates,
        name: "Updates".into(),
        icon: Glyph::RefreshCw,
        body: Body::Own { about, draw },
    })
}

#[derive(IntoElement)]
struct Device {
    version: &'static str,
    restart: Restart,
}

impl RenderOnce for Device {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let status = self.status(window, cx);
        let page = page("Roundhouse", self.version, crate::names::THIS_MACHINE, status, window, cx);
        if updates::own_update(cx) == OwnUpdate::Never {
            return page;
        }
        page.child(channel(updates::channel(cx), false, false, updates::switch_channel, window, cx))
    }
}

impl Device {
    fn status(&self, window: &mut Window, cx: &mut App) -> Status {
        let check = || check_button().on_click(|_, _, cx| updates::check_now(cx));
        let own = updates::own_update(cx);
        if let OwnUpdate::Ready(next) = own {
            let restart = self.restart.clone();
            let action = look::button("restart-to-update", ButtonKind::Main, ControlSize::Regular, "Restart to update")
                .on_click(move |_, window, cx| restart(window, cx));
            return Status::new(Glyph::Download, "Update ready", format!("{next} installs when you quit."))
                .with(action);
        }
        match updates::said(cx) {
            Some(Said::Download(step)) => {
                let title = match step {
                    Download::Verifying => "Verifying update…".to_string(),
                    Download::Percent(n) => format!("Downloading update… {n}%"),
                    Download::UnknownSize => "Downloading update…".to_string(),
                };
                return Status::new(Glyph::Download, title, "You can keep working.");
            }
            Some(Said::Problem(problem)) => {
                let status = Status::problem(problem.summary(), problem.detail.clone());
                return if own == OwnUpdate::Never { status } else { status.with(check()) };
            }
            Some(Said::Checking) => return Status::checking(),
            Some(Said::Answer(_)) | None => {}
        }
        if own == OwnUpdate::Never {
            return Status::info("Manual updates", "This build doesn’t update itself.");
        }
        let checked = updates::checked_at(cx)
            .and_then(|at| i64::try_from(at.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_millis()).ok());
        let status = if updates::ahead_of_stable(cx) {
            Status::ahead()
        } else if let Some(at) = checked {
            Status::current(at, window, cx)
        } else {
            Status::info("No updates checked yet", "Check for a newer version of Roundhouse.")
        };
        status.with(check())
    }
}

pub(super) fn check_button() -> look::Button {
    rows::select("check-for-updates", "Check for updates")
}

pub(super) struct Status {
    icon: Glyph,
    title: String,
    note: String,
    pub(super) action: Option<look::Button>,
}

impl Status {
    pub(super) fn new(icon: Glyph, title: impl Into<String>, note: impl Into<String>) -> Self {
        Self { icon, title: title.into(), note: note.into(), action: None }
    }

    pub(super) fn info(title: &str, note: impl Into<String>) -> Self {
        Self::new(Glyph::Info, title, note)
    }

    pub(super) fn problem(title: impl Into<String>, note: impl Into<String>) -> Self {
        Self::new(Glyph::TriangleAlert, title, note)
    }

    pub(super) fn ahead() -> Self {
        Self::info("You’re ahead of Stable", "You’ll keep this version until Stable has a newer one.")
    }

    pub(super) fn current(at: i64, window: &mut Window, cx: &mut App) -> Self {
        let now = look::now_ms(cx);
        let ago = look::ago(at, now);
        let next = now.saturating_add(look::changes_in_ms(at, now));
        let redraw = window.use_keyed_state("last-update-check", cx, |_, _| RedrawAt::default());
        redraw.update(cx, |redraw, cx| redraw.set(Some(next), cx));
        Self::new(Glyph::CircleCheck, "Up to date", format!("Last checked {ago}"))
    }

    pub(super) fn checking() -> Self {
        Self::new(Glyph::RefreshCw, "Checking for updates…", "You can keep working.")
    }

    pub(super) fn with(mut self, action: look::Button) -> Self {
        self.action = Some(action);
        self
    }
}

pub(super) fn page(name: &'static str, version: &str, machine: &str, status: Status, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let version = if version.is_empty() { machine.to_owned() } else { format!("Version {version} · {machine}") };
    let identity = h_flex()
        .gap(Space::Medium)
        .child(look::app_icon(look::AppIconStyle::Working, look::AppIconSize::Px128, cx))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(Space::XSmall)
                .child(div().typeset(Type::Heading, window).child(name))
                .child(
                    div()
                        .id("installed-version")
                        .aria_label(version.clone())
                        .test_support()
                        .text_color(colors.text_muted)
                        .child(version),
                ),
        )
        .child(
            look::button("changes", ButtonKind::Quiet, ControlSize::Small, "What’s new")
                .after(Icon::new(Glyph::ArrowUpRight).sized(IconSize::Small, window))
                .on_click(|_, _, cx| cx.open_url(crate::sidebar::CHANGELOG)),
        );
    let ink = match status.icon {
        Glyph::CircleCheck => colors.done,
        Glyph::TriangleAlert => colors.error,
        _ => colors.text_muted,
    };
    let state = h_flex()
        .gap(Space::Medium)
        .child(Icon::new(status.icon).sized(IconSize::Large, window).text_color(ink))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(Space::XSmall)
                .child(div().emphasis().child(status.title))
                .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child(status.note)),
        )
        .children(status.action);
    layout::page(layout::FORM)
        .gap(Space::XLarge)
        .child(layout::title("Updates", window))
        .child(look::card(CardKind::Inset, CardWidth::Fills).roomy().child(identity).rule().child(state))
}

pub(super) fn channel(
    selected: Channel,
    shared: bool,
    busy: bool,
    choose: impl Fn(Channel, &mut App) + Clone + 'static,
    window: &Window,
    cx: &App,
) -> Div {
    let name = |channel| match channel {
        Channel::Stable => "Stable",
        Channel::Edge => "Edge",
    };
    let mut note = match selected {
        Channel::Stable => "Get fewer, more predictable updates.",
        Channel::Edge => "Get every change as soon as it ships.",
    }
    .to_owned();
    if shared {
        note.push_str(" This applies to everyone who uses this hub.");
    }
    let menu = rows::select("release-channel", name(selected))
        .accessibility_label(format!("Release channel: {}", name(selected)))
        .off(busy)
        .menu(Anchor::TopRight, move |menu, _, _| {
            let row = |channel, note: &'static str| {
                let choose = choose.clone();
                look::menu_row(name(channel)).chosen(selected == channel).note(note, NoteKind::Detail).on_choose(
                    move |_, cx| {
                        if selected != channel {
                            choose(channel, cx);
                        }
                    },
                )
            };
            menu.width(px(306.0))
                .row(row(Channel::Stable, "Fewer, more predictable updates"))
                .row(row(Channel::Edge, "Every change as it ships"))
        });
    rows::setting("Release channel", note, menu, window, cx)
}
