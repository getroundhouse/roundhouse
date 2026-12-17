use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement, Render, SharedString, Stateful,
    Styled, TestSupportExt as _, Window, div,
};
use look::Typeset as _;
use protocol::client::{HubStart, HubStatus};

use super::restarts::restart_note;
use super::{AppView, ConnectionFailure, Linking, corner, hub_source, hubs, performance, title_bar, window_buttons};
use crate::menus::System;
use crate::names::{MACHINE, THIS_MACHINE};
use crate::sides::{self, AtTheTop, Side};
use crate::warnings::separate_sentence;
use crate::workspace_pane::WorkspacePane;
use crate::{CloseSettings, OpenSettings, ToggleMenus};

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Shortcuts only reach this view through whatever has focus, and focus can end up nowhere, as when what had
        // it goes away.
        if window.focused(cx).is_none() {
            self.focus_what_shows(window, cx);
        }
        self.keep_dialog_current(cx);
        self.place_sidebars(window, cx);
        self.keep_menus_current(window, cx);
        let arranged = crate::sidebar::arrange(self, window, cx);
        if self.settings_open() || Side::Left.shown(cx).is_none() {
            self.sidebar.not_drawn();
        }
        let home = self.home_drawn().then(|| crate::home::arrange(self, window, cx));
        if home.is_none() {
            self.home.not_drawn();
        }
        if let Some(chosen) = self.settings_page(cx) {
            // The workspace's keys are left out, since what they'd act on is hidden.
            let back = cx.listener(|t, _, window, cx| t.close_settings(window, cx));
            let (hub, width) = (self.settings_of_hub(cx), Side::Left.width(cx));
            let switcher = crate::sidebar::switcher(self, window, cx).into_any_element();
            let name = self.hub.remote.as_ref().map_or(THIS_MACHINE, |hub| hub.hub_name.as_str());
            let page = crate::settings::page(&self.settings_focus, width, back, hub, self.linked.clone(), chosen)
                .on_hub(switcher, name.to_owned());
            return self
                .root(div(), window, cx)
                .child(page)
                .children(corner::menus(self, window, cx))
                .children(window_buttons::of_windows(window, cx));
        }
        let main = self.beside_the_sidebar(home, window, cx);
        // Built only while some of it shows.
        let mut sidebar = Side::Left.shown(cx).map(|shown| {
            let sidebar = crate::sidebar::render(self, arranged, window, cx).into_any_element();
            sides::frame(Side::Left, shown, sidebar, cx)
        });
        let over = sidebar.take_if(|_| Side::Left.over(cx));
        let root = self.with_shortcuts(h_flex(), cx);
        self.root(root, window, cx)
            .children(sidebar)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .when_some(self.error.clone(), |d, error| d.child(error_bar(error, window, cx)))
                    .children(self.stopped_strip(self.error.is_none(), window, cx))
                    .child(div().flex_1().min_h_0().child(main)),
            )
            .children(over)
            .children(corner::menus(self, window, cx))
            .child(corner::corner(window, cx))
            .children(window_buttons::of_windows(window, cx))
    }
}

impl AppView {
    /// `home` is Home's rows while it's drawn.
    fn beside_the_sidebar(
        &self,
        home: Option<crate::home::Rows>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(rows) = home {
            return crate::home::page(self, rows, window, cx).into_any_element();
        }
        if let Some(history) = &self.archived
            && matches!(self.linking(), Linking::Ready | Linking::Connecting | Linking::Stopped(_))
        {
            return self.history_view(history, window, cx);
        }
        match self.linking() {
            Linking::Connecting if self.pane_to_draw().is_none() => {
                look::nothing_to_show("Connecting…").into_any_element()
            }
            Linking::Failed(ConnectionFailure::NoKey(detail)) if self.hub.remote.is_none() => without_a_key(detail, cx),
            Linking::Failed(ConnectionFailure::Local(reason)) => failed(reason, cx),
            Linking::Failed(failure) if self.pane_to_draw().is_none() => self.remote_failed(failure, cx),
            Linking::AcrossABreak(status) => {
                let may_restart = hub_source::may_restart(status, self.hub.build_number);
                across_a_break(status, self.hub.build_version, may_restart, cx)
            }
            Linking::Stopped(stopped) if self.pane_to_draw().is_none() => self.stopped(*stopped, cx),
            Linking::Ready | Linking::Connecting | Linking::Failed(_) | Linking::Stopped(_) => {
                match self.pane_to_draw() {
                    Some(pane) => pane.into_any_element(),
                    None if self.records.projects().is_empty() => self.no_projects(cx),
                    None => empty_state(
                        "Start a workspace",
                        "Pick a project in the sidebar and press + to give an agent its own branch.",
                        look::button(
                            "first-new-workspace",
                            look::ButtonKind::Main,
                            look::ControlSize::Large,
                            "New workspace",
                        )
                        .on_click(cx.listener(|t, _, window, cx| t.new_workspace_here(window, cx))),
                    ),
                }
            }
        }
    }

    fn no_projects(&self, cx: &mut Context<Self>) -> AnyElement {
        let (title, body) = match &self.hub.remote {
            Some(remote) => (
                format!("No projects on {}", remote.hub_name),
                "Each workspace is a copy of a project on its own branch, with its own agents. Start by adding a \
                 project from the repositories its GitHub accounts can see, or by its address."
                    .to_owned(),
            ),
            None => (
                "Add a project".to_owned(),
                format!(
                    "Each workspace is a copy of a project on its own branch, with its own agents. Start by adding a \
                     project from a repository on GitHub, or from a folder on this {MACHINE}."
                ),
            ),
        };
        empty_state(
            title,
            body,
            look::button("first-add-project", look::ButtonKind::Main, look::ControlSize::Large, "Add project")
                .on_click(cx.listener(|t, _, window, cx| t.add_repository(window, cx))),
        )
    }

    /// The selected one stays on screen while the app connects to a hub again, and while this machine's hub is
    /// stopped, so what's typed then goes somewhere. `selected_pane` only gives one with a hub to act through.
    pub(in crate::app) fn pane_to_draw(&self) -> Option<Entity<WorkspacePane>> {
        let drawn = matches!(
            self.linking(),
            Linking::Ready
                | Linking::Connecting
                | Linking::Failed(ConnectionFailure::Unreachable)
                | Linking::Stopped(_)
        );
        self.selected().filter(|_| drawn).and_then(|id| self.panes.get(id).cloned())
    }

    fn root(&self, root: Div, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = look::colors(cx);
        let (background, foreground) = (colors.pane, colors.text);
        // Body text is the kit's small size, 14px, a step under the 16px its sizes are measured from, so its other
        // sizes and its spacing come out as the web's do.
        let root = root
            .id("app")
            .track_focus(&self.focus)
            .size_full()
            .bg(background)
            .text_color(foreground)
            .typeset(look::Type::Body, window)
            .on_action(hubs::switch)
            .on_action(|_: &crate::KeyboardShortcuts, window, cx| crate::app::open_shortcuts(window, cx))
            .on_action(cx.listener(performance::toggle))
            .on_action(cx.listener(|t, _: &OpenSettings, window, cx| t.open_settings(window, cx)))
            .on_action(cx.listener(|t, _: &CloseSettings, window, cx| t.close_settings(window, cx)))
            // F10 opens the menus wherever the app draws them.
            .when(System::THIS.draws_the_menus(), |root| {
                root.on_action(cx.listener(|t, _: &ToggleMenus, window, cx| t.toggle_menus(window, cx)))
            })
            .child(self.unreleased.hears());
        title_bar::stands_in(root, window, cx)
    }
}

fn error_bar(error: String, window: &Window, cx: &mut Context<AppView>) -> impl IntoElement {
    let clear = sides::clearance(AtTheTop::AboveTheHeader, window, cx);
    look::banner(look::BannerKind::Error)
        .id("error-bar")
        .clear(clear.start, clear.end)
        .child(div().id("error-text").child(error).test_support())
        .answer(
            look::button("dismiss-error", look::ButtonKind::Borderless, look::ControlSize::Small, "Dismiss").on_click(
                cx.listener(|t, _, _, cx| {
                    t.error = None;
                    cx.notify();
                }),
            ),
        )
}

pub(super) fn switch_to_local(id: &'static str) -> look::Button {
    look::button(id, look::ButtonKind::Outlined, look::ControlSize::Large, format!("Switch to {THIS_MACHINE}"))
        .on_click(|_, window, cx| hubs::select(None, window, cx))
}

pub(super) fn try_again(cx: &mut Context<AppView>) -> look::Button {
    look::button("try-hub-again", look::ButtonKind::Main, look::ControlSize::Large, "Try again")
        .on_click(cx.listener(|t, _, _, cx| t.connect(cx)))
}

fn failed(reason: &str, cx: &mut Context<AppView>) -> AnyElement {
    look::empty(look::EmptyKind::Failed, "Couldn't reach the hub")
        .says(reason.to_string())
        .answer(try_again(cx))
        .into_any_element()
}

/// This computer's hub, which the app can't reach without its key either, so there's no other hub to switch to.
fn without_a_key(detail: &str, cx: &mut Context<AppView>) -> AnyElement {
    look::empty(look::EmptyKind::Failed, "Can’t use this computer’s key")
        .says(format!("{} The app needs it to connect to any hub.", separate_sentence(detail)))
        .answer(try_again(cx))
        .into_any_element()
}

/// `may_restart` is only for an older hub a client started.
fn across_a_break(status: &HubStatus, app_version: &str, may_restart: bool, cx: &mut Context<AppView>) -> AnyElement {
    let versions = format!("The hub is version {}, and this app is {app_version}.", status.hub_version);
    let next = if may_restart {
        restart_note(status)
    } else {
        let older = status.protocol_version < protocol::client::CLIENT_PROTOCOL_VERSION;
        match status.start() {
            HubStart::AsService if older => {
                "It's installed as a service, so it's updated by installing a newer release's hub on its machine."
            }
            // A hub a client started that's older is one the app may restart.
            HubStart::OnDemand | HubStart::AsService => "It's newer than this app, so the app needs updating.",
            HubStart::ByHand => {
                "It was started by hand, so it's yours to update or stop. To stop it and its agents, run \"roundhouse hub stop\"."
            }
        }
        .to_string()
    };
    let action = if may_restart {
        let pid = status.pid;
        look::button("restart-hub", look::ButtonKind::Main, look::ControlSize::Large, "Restart the hub")
            .on_click(cx.listener(move |t, _, _, cx| t.restart_hub(pid, cx)))
    } else {
        try_again(cx)
    };
    look::empty(look::EmptyKind::Failed, "This app can't talk to the running hub")
        .says(versions)
        .says(next)
        .answer(action)
        .into_any_element()
}

fn empty_state(title: impl Into<SharedString>, body: impl Into<SharedString>, action: look::Button) -> AnyElement {
    look::empty(look::EmptyKind::Missing, title).says(body).answer(action).into_any_element()
}
