use std::rc::Rc;

use client_core::Data;
use client_core::records::Snapshot;
use client_ui::use_command;
use gpui_kit::assets::IconName;
use gpui_kit::{App, IntoElement, ParentElement as _, RenderOnce, Window, div};
use protocol::client::machines::SaveWorkspaceScripts;
use protocol::model::Project;

use super::screens::{SaveScripts, ScriptContext, ScriptDraft, WorkspaceScripts};
use super::{Body, OfHub, Page, PageId};

pub(super) fn page(project: &Project, hub: &OfHub) -> Page {
    let project = project.clone();
    let records = hub.records.clone();
    let enabled = hub.asking.is_some();
    Page {
        id: PageId::WorkspaceScripts(project.id.clone()),
        name: project.name.clone().into(),
        icon: IconName::SquareTerminal,
        body: Body::Own {
            about: "Workspace scripts Setup Archive Script variables",
            draw: Box::new(move |within| {
                Scripts { within: within.clone(), project: project.clone(), records: records.clone(), enabled }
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
    enabled: bool,
}

const UPDATE: &str = "Update the hub to edit workspace scripts.";

impl RenderOnce for Scripts {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let project = self.project;
        let key = format!("scripts-{}-{}", self.within.chosen.entity_id(), project.id);
        // Goes at client protocol 7. Hubs on 6 can still keep scripts on each provider.
        let Some(saved) = project.workspace_scripts.as_ref() else {
            return div().child(UPDATE);
        };
        let draft = window.use_keyed_state(key.clone(), cx, |window, cx| ScriptDraft::new(saved.clone(), window, cx));
        let command = use_command(format!("{key}-save"), window, cx);
        let machine = self.within.machine_info(&key, window, cx);
        let info = match machine.query.read(cx) {
            Data::Ready(info) => info,
            Data::Failed(rrpc::Error::Unsupported) => return div().child(UPDATE),
            Data::Waiting | Data::Failed(_) => {
                return div().child(machine.error(cx).unwrap_or_else(|| "Waiting for the hub…".into()));
            }
        };
        let (hub_id, hub_name) = (info.hub.clone(), info.name.clone());
        let error = command.status(cx).failure().map(str::to_owned);
        let id = project.id.clone();
        let save = (self.enabled && !command.status(cx).is_waiting()).then(|| {
            Rc::new(move |scripts, cx: &mut App| {
                let edit = SaveWorkspaceScripts { project: id.clone(), expected: project.rev, scripts };
                command.start("save workspace scripts", machine.api.save_workspace_scripts(edit), cx);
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
            hub_id: &hub_id,
            hub_name: &hub_name,
        });
        WorkspaceScripts { context, draft: &draft, saved, save, error }.draw(window, cx)
    }
}
