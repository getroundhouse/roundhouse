use client_ui::model_selection::ChooseModel;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{Action, App, Window};

use crate::app::AppView;
use crate::app::hubs::SwitchHub;
use crate::keys;
use crate::sides::{Side, Sidebar};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    Workspace,
    App,
    Cycle,
    Destination,
}

pub(super) struct Command {
    pub name: String,
    pub icon: Lucide,
    pub binding: Option<String>,
    pub action: Box<dyn Action>,
    pub group: Group,
}

impl Command {
    pub(super) fn matches_group(&self, query: &str) -> bool {
        match self.group {
            Group::Cycle => matches!(query, "hub" | "hubs" | "cycle" | "cycle hubs" | "switch hubs"),
            Group::Destination => matches!(query, "hub" | "hubs" | "go to hub" | "switch hubs"),
            Group::Workspace | Group::App => false,
        }
    }
}

pub(super) fn commands(app: &AppView, window: &Window, cx: &App) -> Vec<Command> {
    let mut commands = Vec::new();
    let mut add = |group, name: &str, icon, action: Box<dyn Action>| {
        if window.is_action_available(&*action, cx) {
            let binding = keys::primary(&*action, cx);
            commands.push(Command { name: name.to_owned(), icon, binding, action, group });
        }
    };
    let left = Side::Left.state(cx) == Sidebar::Open;
    let right = app.selected_pane().is_some_and(|pane| pane.read(cx).changes_open(cx));
    add(Group::App, "New workspace…", Lucide::Plus, Box::new(crate::NewWorkspace));
    add(Group::Workspace, "New chat", Lucide::MessageSquare, Box::new(crate::NewChat));
    add(Group::Workspace, "Lower model level", Lucide::ArrowLeft, Box::new(ChooseModel::Lower));
    add(Group::Workspace, "Raise model level", Lucide::ArrowRight, Box::new(ChooseModel::Higher));
    add(Group::Workspace, "Reset model selection", Lucide::RotateCcw, Box::new(crate::ResetModel));
    add(Group::Workspace, "New terminal", Lucide::SquareTerminal, Box::new(crate::NewTerminal));
    add(
        Group::App,
        if left { "Hide sidebar" } else { "Show sidebar" },
        Lucide::PanelLeftClose,
        Box::new(crate::ToggleSidebar),
    );
    add(
        Group::Workspace,
        if right { "Hide sidebar of changes" } else { "Show sidebar of changes" },
        Lucide::PanelRightClose,
        Box::new(crate::ToggleDiff),
    );
    add(Group::Workspace, "Show or hide chat diagnostics", Lucide::Activity, Box::new(crate::ToggleChatDiagnostics));
    add(Group::App, "Settings…", Lucide::Settings, Box::new(crate::OpenSettings));
    add(Group::App, "Keyboard shortcuts…", Lucide::Keyboard, Box::new(crate::KeyboardShortcuts));

    let hubs = crate::settings::get(cx).hubs;
    if !hubs.is_empty() {
        let current = match &app.hub.remote {
            Some(remote) => hubs.iter().position(|h| h.hub_key == remote.hub_key).map(|i| i + 1),
            None => Some(0),
        };
        for (action, name) in keys::catalog::hub_actions(&hubs) {
            let (group, icon) = match action {
                SwitchHub::Next => (Group::Cycle, Lucide::ArrowDown),
                SwitchHub::Previous => (Group::Cycle, Lucide::ArrowUp),
                SwitchHub::At(i) if Some(i) == current => continue,
                SwitchHub::At(0) => (Group::Destination, Lucide::Laptop),
                SwitchHub::At(_) => (Group::Destination, Lucide::Server),
            };
            add(group, name, icon, Box::new(action));
        }
    }
    commands
}
