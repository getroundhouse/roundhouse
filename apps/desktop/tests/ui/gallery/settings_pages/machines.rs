#![cfg(test)]
use std::rc::Rc;

use client_core::records::Snapshot;
use desktop::settings_pages::{
    Cli, Commands, Connections, Installation, Machines, ProviderPage, ScriptContext, ScriptDraft, WorkspaceScripts,
};
use gpui_kit::{Context, Div, IntoElement, Render, Window};
use protocol::model::{AgentKind, ConfiguredProvider, HubId, ProviderSettings, ProviderStatus};

use super::super::worlds;
use super::picture::{draw, snapshot};

enum View {
    Scripts { expanded: bool, empty: bool },
    Providers(ProviderPage),
    Machines,
}

struct Settings {
    view: View,
    records: Snapshot,
    installations: Vec<Installation>,
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width - look::Space::XXLarge.size() * 2.0;
        let hub = "Mac Studio";
        let records = &self.records;
        let project = records.projects().iter().find(|p| p.name == "roundhouse").unwrap();
        match &self.view {
            View::Providers(selected) => {
                let page = Connections {
                    providers: &records.provider_configurations(),
                    records,
                    hub,
                    installations: &self.installations,
                    selected,
                    disabled: false,
                    handle: Rc::new(|_, _, _| {}),
                };
                page.draw(width, window, cx, |_, _, _| panic!("the general page is drawn in the provider gallery"))
            }
            View::Machines => {
                let machines = Machines {
                    providers: &records.provider_configurations(),
                    project,
                    hub,
                    disabled: false,
                    handle: Rc::new(|_, _, _| {}),
                };
                machines.draw(width, window, cx, |provider| {
                    let size =
                        if provider.name.as_str() == "remote" { "4 CPUs  ·  8 GiB" } else { "Provider default" };
                    Some((size.into(), "Not built"))
                })
            }
            View::Scripts { expanded, empty } => self.scripts(*expanded, *empty, window, cx),
        }
    }
}

impl Settings {
    fn scripts(&self, expanded: bool, empty: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let project = self.records.projects().iter().find(|p| p.name == "roundhouse").unwrap();
        let saved = if empty {
            Commands::default()
        } else {
            let setup = "set -e\n./scripts/setup\nif [[ $ROUNDHOUSE_PROVIDER_ID == remote ]]; then\n  ./scripts/start-cache\nfi";
            Commands { setup: setup.into(), archive: "./scripts/archive".into() }
        };
        let draft = window.use_keyed_state("scripts", cx, |window, cx| {
            let mut draft = ScriptDraft::new(saved.clone(), window, cx);
            draft.expanded = expanded;
            draft
        });
        let context = ScriptContext {
            providers: Ok(&self.records.provider_configurations()),
            project_id: &project.id,
            project_name: &project.name,
            hub_id: &HubId::from("7049e843ca594a5d835fe8c0095d8aca"),
            hub_name: "Mac Studio",
            preferred: project.preferred_provider(),
        };
        WorkspaceScripts { draft: &draft, context: expanded.then_some(context), saved: &saved, save: None, error: None }
            .draw(window, cx)
    }
}

fn connections() -> protocol::model::Records {
    let hub = worlds::shared();
    let mut list = hub.connect("machines").unwrap().records().unwrap();
    let remote = list.providers.iter().find(|p| p.name.as_str() == "remote").unwrap();
    let settings = ProviderSettings { label: Some("Build farm".into()), ..Default::default() };
    let farm =
        ConfiguredProvider { name: "farm".into(), settings: Some(settings), is_default: false, ..remote.clone() };
    list.providers.push(farm);
    list
}

fn records(only_local: bool) -> Snapshot {
    let mut list = connections();
    if only_local {
        list.providers.retain(|p| p.name.is_local());
        list.providers[0].is_default = true;
    }
    snapshot(list)
}

#[test]
fn the_provider_list_only_marks_connections_that_need_attention() {
    let mut list = connections();
    for provider in &mut list.providers {
        provider.status = match provider.name.as_str() {
            "farm" => ProviderStatus::Failed,
            "remote" => ProviderStatus::Disconnected,
            _ if provider.name.is_local() => ProviderStatus::Connected,
            _ => ProviderStatus::Connecting,
        };
    }
    let records = snapshot(list);
    let mut differences = Vec::new();
    for (name, width, page) in
        [("provider-warnings", 1032.0, ProviderPage::Settings), ("provider-warnings-small", 560.0, ProviderPage::List)]
    {
        let view = Settings { view: View::Providers(page), records: records.clone(), installations: installed() };
        differences.extend(draw(name, width, 660.0, view));
    }
    spec_screens::report(&differences);
}

fn installed() -> Vec<Installation> {
    [
        (AgentKind::Claude, "Claude Code", "2.1.347", "~/.local/bin/claude"),
        (AgentKind::Codex, "Codex", "0.177.4", "/opt/homebrew/bin/codex"),
        (AgentKind::Antigravity, "Antigravity", "1.5.32", "~/.local/bin/agy"),
    ]
    .into_iter()
    .map(|(agent, name, version, path)| Installation {
        agent,
        name: name.into(),
        choice: Cli::Managed,
        managed_version: Some(version.into()),
        system_path: Some(path.into()),
    })
    .collect()
}

#[test]
fn a_shared_default_local_installations_and_a_missing_system_copy() {
    let mut differences = Vec::new();
    let records = records(false);
    for (name, width, selected) in [
        ("provider-settings", 1032.0, ProviderPage::Settings),
        ("providers-small", 560.0, ProviderPage::List),
        ("provider-settings-small", 560.0, ProviderPage::Settings),
        ("installations", 1032.0, ProviderPage::Installations(Some(AgentKind::Codex))),
    ] {
        let view = Settings { view: View::Providers(selected), records: records.clone(), installations: installed() };
        differences.extend(draw(name, width, 660.0, view));
    }
    for (name, path) in [("system-cli", Some("/opt/homebrew/bin/codex")), ("missing-cli", None)] {
        let mut installations = installed();
        installations[1].choice = Cli::System;
        installations[1].system_path = path.map(String::from);
        let view = Settings {
            view: View::Providers(ProviderPage::Installations(None)),
            records: records.clone(),
            installations,
        };
        differences.extend(draw(name, 560.0, 635.0, view));
    }
    spec_screens::report(&differences);
}

#[test]
fn a_projects_machines_and_its_shared_scripts() {
    look::preload_highlighting();
    let mut differences = Vec::new();
    for (name, width, height, view, only) in [
        ("machines", 800.0, 660.0, View::Machines, false),
        ("machines-small", 520.0, 670.0, View::Machines, false),
        ("machines-local", 800.0, 390.0, View::Machines, true),
        ("scripts-empty", 800.0, 775.0, View::Scripts { expanded: false, empty: true }, false),
        ("scripts", 800.0, 775.0, View::Scripts { expanded: false, empty: false }, false),
        ("variables", 800.0, 1060.0, View::Scripts { expanded: true, empty: false }, false),
        ("variables-small", 520.0, 1080.0, View::Scripts { expanded: true, empty: false }, false),
    ] {
        let page = Settings { view, records: records(only), installations: vec![] };
        differences.extend(draw(name, width, height, page));
    }
    spec_screens::report(&differences);
}
