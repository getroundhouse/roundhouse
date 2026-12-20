use std::rc::Rc;

use client_core::Hub;
use client_core::records::Snapshot;
use gpui_kit::assets::IconName;
use gpui_kit::{App, IntoElement, ParentElement as _, RenderOnce, Window, div};
use protocol::client::machines::SaveWorkspaceScripts;
use protocol::model::Project;

use super::machine_info::Machine;
use super::screens::{SaveScripts, ScriptContext, ScriptDraft, WorkspaceScripts};
use super::{Body, OfHub, Page, PageId};

pub(super) fn page(project: &Project, hub: &OfHub) -> Page {
    let project = project.clone();
    let records = hub.records.clone();
    let hub = hub.asking.as_ref().map(|a| a.hub.clone());
    Page {
        id: PageId::WorkspaceScripts(project.id.clone()),
        name: project.name.clone().into(),
        icon: IconName::SquareTerminal,
        body: Body::Own {
            about: "Workspace scripts Setup Archive Script variables",
            draw: Box::new(move |within| {
                Scripts { within: within.clone(), project: project.clone(), records: records.clone(), hub: hub.clone() }
                    .into_any_element()
            }),
        },
    }
}

#[derive(IntoElement)]
struct Scripts {
    within: super::Within,
    project: Project,
    records: Snapshot,
    hub: Option<Hub>,
}

#[derive(Default)]
struct Saving {
    busy: bool,
    error: Option<String>,
}

impl RenderOnce for Scripts {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let project = self.project;
        let key = format!("scripts-{}", project.id);
        // Goes at client protocol 7. Hubs on 6 can still keep scripts on each provider.
        let Some(saved) = project.workspace_scripts.as_ref() else {
            return div().child("Update the hub to edit workspace scripts.");
        };
        let draft = window.use_keyed_state(key.clone(), cx, |window, cx| ScriptDraft::new(saved.clone(), window, cx));
        let state = window.use_keyed_state(format!("{key}-saving"), cx, |_, _| Saving::default());
        let machine = Machine::read(&key, self.hub.as_ref(), window, cx);
        let Some(info) = machine.read(cx).info.clone() else {
            return div().child(machine.read(cx).error.clone().unwrap_or_else(|| "Waiting for the hub…".into()));
        };
        let error = state.read(cx).error.clone();
        let id = project.id.clone();
        let save = self.hub.filter(|_| !state.read(cx).busy).map(|hub| {
            Rc::new(move |scripts, cx: &mut App| {
                state.update(cx, |state, cx| {
                    if state.busy {
                        return;
                    }
                    state.busy = true;
                    state.error = None;
                    let answer = hub.ask(SaveWorkspaceScripts { project: id.clone(), expected: project.rev, scripts });
                    cx.spawn(async move |this, cx| {
                        let reply = answer.recv().await;
                        let _ = this.update(cx, |state, cx| {
                            state.busy = false;
                            state.error = reply.err().map(|e| e.to_string());
                            cx.notify();
                        });
                    })
                    .detach();
                    cx.notify();
                });
            }) as SaveScripts
        });
        let providers = draft
            .read(cx)
            .expanded
            .then(|| self.within.configurations(&self.records, window, cx).map(|list| list.value));
        let context = providers.as_ref().map(|providers| ScriptContext {
            project_id: &project.id,
            project_name: &project.name,
            preferred: project.preferred_provider(),
            providers: providers.as_deref().map_err(String::as_str),
            hub_id: &info.hub,
            hub_name: &info.name,
        });
        WorkspaceScripts { context, draft: &draft, saved, save, error }.draw(window, cx)
    }
}
