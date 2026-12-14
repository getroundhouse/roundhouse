//! What a sheet asks before something is done to the hub showing. It's kept with that hub, so it shows over its
//! screens whenever they show.

use gpui_kit::{AnyElement, Context, ElementId, IntoElement as _, SharedString, Window};
use protocol::model::{AgentKind, ProjectId, RepositoryId, WorkspaceId};

use super::MobileApp;
use crate::safe_area;

pub(super) enum Asking {
    Archive {
        id: WorkspaceId,
        named: SharedString,
    },
    ArchiveAnyway {
        id: WorkspaceId,
        reason: SharedString,
    },
    /// Which of `agents`, those the hub offered when the repository was tapped, a new workspace's first chat runs.
    Agent {
        project: ProjectId,
        repository: Option<RepositoryId>,
        named: SharedString,
        agents: Vec<(AgentKind, SharedString)>,
    },
}

impl MobileApp {
    pub(super) fn ask(&mut self, asking: Option<Asking>, cx: &mut Context<Self>) {
        if let Some(followed) = self.followed_mut() {
            followed.asking = asking;
        }
        cx.notify();
    }

    pub(super) fn asking_sheet(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let asking = self.followed()?.asking.as_ref()?;
        let bottom = safe_area::insets(window, cx).safe_area.bottom;
        let cancel = cx.listener(|app, _, _, cx| app.ask(None, cx));
        let sheet = match asking {
            Asking::Archive { id, named } => {
                let id = id.clone();
                look::action_sheet(format!("Archive {named}?")).removes(
                    "archive",
                    "Archive",
                    cx.listener(move |app, _, _, cx| app.archive(id.clone(), false, cx)),
                )
            }
            Asking::ArchiveAnyway { id, reason } => {
                let id = id.clone();
                look::action_sheet("Archive anyway?").says(reason.clone()).removes(
                    "archive-anyway",
                    "Archive anyway",
                    cx.listener(move |app, _, _, cx| app.archive(id.clone(), true, cx)),
                )
            }
            Asking::Agent { project, repository, named, agents } => {
                let mut sheet = look::action_sheet(format!("Which agent should work in a new workspace in {named}?"));
                for (kind, name) in agents {
                    let (kind, project, repository) = (*kind, project.clone(), repository.clone());
                    let id = ElementId::Name(format!("agent-{}", kind.as_str()).into());
                    sheet = sheet.choice(
                        id,
                        name.clone(),
                        cx.listener(move |app, _, window, cx| {
                            app.ask(None, cx);
                            app.create_workspace(project.clone(), repository.clone(), Some(kind), window, cx);
                        }),
                    );
                }
                sheet
            }
        };
        Some(sheet.clear(bottom).on_cancel(cancel).into_any_element())
    }
}
