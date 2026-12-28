use serde::{Deserialize, Serialize};

use super::Outcome;
use super::new_workspace::{NewWorkspaceCreate, NewWorkspaceMade};
use super::titles::RenameOutcome;
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{SetupAttempt, Workspace, WorkspaceId};

// A fresh clone can take thirty minutes before setup and the first prompt.
const WORKTREE_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(35);
// Allow a worker to start and the model to spend thirty seconds generating the title.
const TITLE_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(1);

#[rrpc::service]
pub trait Workspaces {
    #[rpc(timeout = RPC_TIMEOUT)]
    fn rename(request: WorkspaceRename) -> Command<RenameOutcome>;

    #[rpc(timeout = WORKTREE_TIMEOUT)]
    fn create(request: NewWorkspaceCreate) -> Command<Outcome<NewWorkspaceMade>>;

    #[rpc(timeout = WORKTREE_TIMEOUT)]
    fn archive(request: WorkspaceArchive) -> Command<Outcome<Workspace>>;

    #[rpc(timeout = WORKTREE_TIMEOUT)]
    fn restore(request: WorkspaceRestore) -> Command<Outcome<Workspace>>;

    #[rpc(timeout = TITLE_TIMEOUT)]
    fn regenerate_title(request: WorkspaceRegenerateTitle) -> Command<Outcome<Workspace>>;

    /// Expires once the hub no longer has the workspace.
    #[subscription]
    fn running_setup(id: WorkspaceId) -> State<SetupProgress, SetupProgress>;

    /// Ends the setup shown. It counts as failed once its script has gone, and only then does what waits for it go
    /// ahead. The reply says the hub has saved this, or that the attempt was over already.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn skip_setup(id: WorkspaceId, attempt: SetupAttempt) -> Command<Result<(), SkipSetupRefusal>>;
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SetupProgress {
    #[n(1)]
    pub running: Option<RunningSetup>,
}

impl rrpc::Apply<Self> for SetupProgress {
    fn apply(&mut self, next: Self, _: u64) -> rrpc::Result<()> {
        *self = next;
        Ok(())
    }
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunningSetup {
    #[n(1)]
    pub attempt: SetupAttempt,
    /// Someone skipped it, and its script hasn't gone yet.
    #[n(2)]
    pub skipping: bool,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipSetupRefusal {
    #[n(1)]
    NoWorkspace,
}

impl std::fmt::Display for SkipSetupRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoWorkspace => f.write_str("This workspace no longer exists."),
        }
    }
}

/// Fails if work would be lost or the archive script fails, unless `force` is set. The branch is kept.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceArchive {
    #[n(1)]
    pub id: WorkspaceId,
    #[n(2)]
    pub force: bool,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceRestore {
    #[n(1)]
    pub id: WorkspaceId,
}

/// Nothing generated replaces the title typed. It's tidied as [`Title::typed`](crate::model::Title::typed) says, and
/// refused if that leaves nothing or too much.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceRename {
    #[n(1)]
    pub id: WorkspaceId,
    #[n(2)]
    pub title: String,
}

/// Titles the workspace from every prompt its chats have had, by a small model, and replies once that has answered.
/// The new title replaces even one typed, but a title set meanwhile stays. Refused as a conflict unless the workspace
/// is ready and a chat has had a prompt with something typed in it.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceRegenerateTitle {
    #[n(1)]
    pub id: WorkspaceId,
}

/// Asks for one file's [`FileDiff`]. Keyed by the file's path and whether it's untracked, since one path can be two
/// entries, as a file taken out of git's index and left in the worktree is, and by where a rename moved it from.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceFileDiff {
    pub id: WorkspaceId,
    pub path: String,
    /// Whether to diff the untracked entry. Otherwise it's the tracked one, or the untracked one where git tracks
    /// nothing there, which is how a worker from before this field answers whatever's asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untracked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// 0, or the `next_line` of the page before.
    #[serde(default)]
    pub first_line: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceSetupLog {
    pub id: WorkspaceId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SetupLog {
    pub text: String,
}

/// Copies local files and runs the setup script again. Refused while setup is running.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceRerunSetup {
    pub id: WorkspaceId,
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::client::v7::ClientToHub;
    use crate::model::{NewWorkspaceDraftToKeep, Title};

    #[test]
    fn workspace_changes_take_one_independent_attempt_on_seven() {
        let spec = ClientToHub::spec();
        for (name, minutes) in [
            ("Workspaces.create", 35),
            ("Workspaces.archive", 35),
            ("Workspaces.restore", 35),
            ("Workspaces.regenerate_title", 1),
        ] {
            let method = spec.method(name).unwrap();
            assert_eq!(method.kind, rrpc::Kind::Command);
            assert_eq!(method.timeout, Some(Duration::from_mins(minutes)));
            assert!(!method.ordered);
        }
    }

    #[test]
    fn creation_keeps_the_workspace_id_repository_provider_and_prompt_files_chosen() {
        let request = NewWorkspaceCreate {
            section: Some("release".into()),
            made_of: NewWorkspaceDraftToKeep {
                project_id: Some("p".into()),
                repository_id: Some("r".into()),
                provider: Some("local".into()),
                text: "fix the login".into(),
                files: vec!["f1".into()],
                ..Default::default()
            },
            client_request_id: "q".into(),
            workspace_id: Some("w".into()),
        };
        let bytes = rrpc::encode(&request).unwrap();

        assert_eq!(rrpc::decode::<NewWorkspaceCreate>(&bytes).unwrap(), request);
    }

    #[test]
    fn an_older_hub_reads_a_creation_without_its_workspace_id_and_an_older_client_names_none() {
        #[rrpc::message]
        struct Before {
            #[n(1)]
            made_of: NewWorkspaceDraftToKeep,
            #[n(2)]
            client_request_id: crate::model::ClientRequestId,
            #[n(3)]
            section: Option<crate::model::SectionId>,
        }
        let request = NewWorkspaceCreate {
            made_of: NewWorkspaceDraftToKeep::default(),
            client_request_id: "q".into(),
            section: None,
            workspace_id: Some("w".into()),
        };

        let older = rrpc::decode::<Before>(&rrpc::encode(&request).unwrap()).unwrap();
        let from_older = rrpc::decode::<NewWorkspaceCreate>(&rrpc::encode(&older).unwrap()).unwrap();

        assert_eq!(from_older, NewWorkspaceCreate { workspace_id: None, ..request });
    }

    #[test]
    fn a_stored_title_that_reads_as_empty_does_not_lose_the_creation_reply() {
        let mut made = NewWorkspaceMade {
            workspace: crate::fixtures::workspace("w"),
            session: crate::fixtures::session("s"),
            unchosen: None,
            unsent: None,
        };
        made.workspace.title = Some(Title::stored("  \n".into()));
        made.session.title = Some(Title::stored("one\n two".into()));

        let bytes = rrpc::encode(&made).unwrap();
        made.workspace.title = None;
        made.session.title = Title::tidied("one two");
        assert_eq!(rrpc::decode::<NewWorkspaceMade>(&bytes).unwrap(), made);
    }
}
