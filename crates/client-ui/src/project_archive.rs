//! Confirmations shared by the project settings and workspace history.
use look::{ButtonKind, ControlSize, Dialog};

#[derive(Clone, Copy, Debug)]
pub enum ArchivePrompt {
    Archive,
    Busy,
    Archiving,
    Interrupted,
    Remove,
    Replace,
    LastRepository,
    RestoreProject,
    RestoreRepository,
    RestoreBoth,
    DeleteProject,
    DeleteWorkspace,
}

impl ArchivePrompt {
    pub fn dialog(self, project: &str, repo: &str) -> Dialog {
        match self {
            Self::Archive => confirm(
                format!("Archive {project}?"),
                "This also archives the project’s workspaces. You can restore them later.",
                "Archive project",
            ),
            Self::Busy => destructive(
                format!("Archive {project}?"),
                "This project has unfinished work. You may lose it if you archive now.",
                "Discard and archive",
            ),
            Self::Archiving => look::dialog(format!("Archiving {project}…"))
                .lead("You can close this while archiving finishes.")
                .closes(look::button("close", ButtonKind::Edged, ControlSize::Regular, "Close")),
            Self::Interrupted => confirm(
                format!("Couldn’t archive {project}"),
                "Some workspaces couldn’t be archived. The project is still active.",
                "Try again",
            ),
            Self::Remove => confirm(
                format!("Remove {repo} from {project}?"),
                "This archives workspaces in this project that use the repository. The repository stays intact.",
                "Remove from project",
            ),
            Self::Replace => confirm(
                format!("Change repositories in {project}?"),
                "Removing a repository archives the workspaces that use it in this project. The repository stays intact.",
                "Save changes",
            ),
            Self::LastRepository => last_repository(project),
            Self::RestoreProject => confirm(
                format!("Restore {project} too?"),
                "This workspace belongs to an archived project. Its other workspaces will stay archived.",
                "Restore both",
            ),
            Self::RestoreRepository => confirm(
                format!("Add {repo} back?"),
                format!("Restoring this workspace adds the repository back to {project}."),
                "Add and restore",
            ),
            Self::RestoreBoth => confirm(
                format!("Restore {project} and add {repo}?"),
                "This workspace needs both. The project’s other workspaces will stay archived.",
                "Restore and add repository",
            ),
            Self::DeleteProject => destructive(
                format!("Delete {project} permanently?"),
                "This deletes the project and all its workspaces and chats. You’ll lose any work saved only here.",
                "Delete project",
            ),
            Self::DeleteWorkspace => destructive(
                "Delete this workspace permanently?",
                "This deletes the workspace and its chats. You’ll lose any work saved only here.",
                "Delete workspace",
            ),
        }
    }
}

fn last_repository(project: &str) -> Dialog {
    confirm(
        format!("Archive {project} instead?"),
        "Every project needs a repository. You can choose a replacement or archive the project.",
        "Archive project…",
    )
    .start(look::button("manage", ButtonKind::Quiet, ControlSize::Regular, "Manage repositories"))
}

fn confirm(
    title: impl Into<gpui_kit::SharedString>,
    lead: impl Into<gpui_kit::SharedString>,
    answer: &'static str,
) -> Dialog {
    ask(title, lead, answer, ButtonKind::Main)
}

fn destructive(
    title: impl Into<gpui_kit::SharedString>,
    lead: impl Into<gpui_kit::SharedString>,
    answer: &'static str,
) -> Dialog {
    ask(title, lead, answer, ButtonKind::Removes)
}

fn ask(
    title: impl Into<gpui_kit::SharedString>,
    lead: impl Into<gpui_kit::SharedString>,
    answer: &'static str,
    kind: ButtonKind,
) -> Dialog {
    look::dialog(title)
        .lead(lead)
        .careful()
        .closes(look::button("cancel", ButtonKind::Quiet, ControlSize::Regular, "Cancel"))
        .confirms(look::button("confirm", kind, ControlSize::Regular, answer))
}

pub fn remove_unfinished(project: &str) -> Dialog {
    destructive(
        format!("Change repositories in {project}?"),
        "This project has unfinished work. You may lose it if you continue.",
        "Discard and continue",
    )
}
