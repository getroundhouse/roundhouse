use protocol::client::workspaces::RunningSetup;
use protocol::model::{ChatId, SetupAttempt, SetupStatus, WorkspaceStatus};
use serde::{Deserialize, Serialize};

/// Unique within a workspace, including across restarts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempt(u64);

impl Attempt {
    pub(crate) fn number(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Checking,
    ClosingAdmission,
    Stopping,
    Recording,
    Script,
    Verifying,
    Removing,
    Reopening,
    Restoring,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub id: Attempt,
    pub phase: Phase,
    pub confirmed: bool,
}

/// The workspace row already stores the status and setup result.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Progress {
    serial: u64,
    setup: Option<SetupAttempt>,
    #[serde(default)]
    skipping_setup: bool,
    action: Option<Action>,
}

impl Progress {
    pub(crate) fn running_setup(self) -> Option<RunningSetup> {
        self.setup.map(|attempt| RunningSetup { attempt, skipping: self.skipping_setup })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub status: WorkspaceStatus,
    pub setup: SetupStatus,
    pub(crate) progress: Progress,
}

#[derive(Clone, Copy, Debug)]
pub enum Input {
    StartSetup,
    SkipSetup(SetupAttempt),
    SetupEnded(SetupAttempt, Option<i32>),
    Archive,
    ArchiveAnyway,
    Restore,
    Observed(Action, Evidence),
    RecheckChats,
    /// A chat's own commit claimed the workspace, so publish what it saved.
    Refresh,
}

/// The caller supplies only confirmed results. An unknown outcome leaves the phase unchanged.
#[derive(Clone, Copy, Debug)]
pub enum Evidence {
    Inspected {
        files_at_risk: bool,
    },
    /// No new work can enter the worker. An earlier delivery can still be waiting for its agent, and only stopping the
    /// chats settles that.
    AdmissionClosed,
    /// Every earlier delivery has an outcome. Setup, agent processes and other file users have all exited.
    Drained,
    ScriptEnded {
        succeeded: bool,
    },
    /// Required backups exist and any required file recheck passed.
    Verified,
    RemovalConfirmed,
    /// The worktree remains, but the worker may have closed for good.
    Blocked,
    /// Another worker is there to take new work.
    Usable,
    Restored,
    RestoreFailed,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Risks {
    pub files: bool,
    pub work: Vec<(ChatId, Work)>,
}

/// What archiving would stop in a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Work {
    Turn,
    Approval,
    Background,
    Follow,
    Prompt,
    /// Its agent can't be asked, so it may be working.
    Unknown,
}

#[derive(Default)]
pub(crate) struct Chats {
    pub at_risk: Vec<(ChatId, Work)>,
    pub unsettled: bool,
}

impl View {
    pub fn action(self) -> Option<Action> {
        self.progress.action
    }

    pub fn setup_attempt(self) -> Option<SetupAttempt> {
        self.progress.setup
    }

    /// Its script may not have gone yet.
    pub(crate) fn skipping_setup(self) -> bool {
        self.progress.skipping_setup
    }

    pub(crate) fn stopping(self) -> bool {
        self.action().is_some_and(|a| matches!(a.phase, Phase::Stopping | Phase::Recording))
    }

    /// A refusal leaves the current state intact. A warning ends this archive attempt.
    pub(crate) fn decide(mut self, input: Input, chats: Chats) -> Option<(Self, Option<Risks>)> {
        let ready = self.status == WorkspaceStatus::Ready && self.action().is_none();
        match input {
            Input::StartSetup if ready && self.setup != SetupStatus::Running => self.start_setup(),
            Input::SkipSetup(id) if self.setup_attempt() == Some(id) && !self.skipping_setup() => {
                self.progress.skipping_setup = true;
            }
            Input::SetupEnded(id, code) if self.setup_attempt() == Some(id) && self.setup == SetupStatus::Running => {
                // A script that catches the signal can still exit with 0.
                let code = code.filter(|_| !self.skipping_setup());
                self.setup = if code == Some(0) { SetupStatus::Succeeded } else { SetupStatus::Failed { code } };
                self.progress.setup = None;
            }
            Input::Archive | Input::ArchiveAnyway if ready => {
                let confirmed = matches!(input, Input::ArchiveAnyway);
                let phase = if confirmed { Phase::ClosingAdmission } else { Phase::Checking };
                self.begin(WorkspaceStatus::Archiving, phase, confirmed);
            }
            Input::Restore if self.status == WorkspaceStatus::Archived && self.action().is_none() => {
                self.begin(WorkspaceStatus::Restoring, Phase::Restoring, false);
            }
            Input::RecheckChats => {
                let mut action = self.action().filter(|a| a.phase == Phase::Recording && !chats.unsettled)?;
                action.phase = Phase::Script;
                self.progress.action = Some(action);
            }
            Input::Refresh => {}
            Input::Observed(observed, evidence) => {
                let action = self.action().filter(|a| *a == observed)?;
                return self.advance(action, evidence, chats);
            }
            Input::StartSetup
            | Input::SkipSetup(_)
            | Input::SetupEnded(..)
            | Input::Archive
            | Input::ArchiveAnyway
            | Input::Restore => return None,
        }
        Some((self, None))
    }

    fn start_setup(&mut self) {
        self.progress.serial += 1;
        self.progress.setup = Some(SetupAttempt(self.progress.serial));
        self.progress.skipping_setup = false;
        self.setup = SetupStatus::Running;
    }

    fn begin(&mut self, status: WorkspaceStatus, phase: Phase, confirmed: bool) {
        self.progress.serial += 1;
        self.status = status;
        self.progress.action = Some(Action { id: Attempt(self.progress.serial), phase, confirmed });
    }

    fn finish(&mut self, status: WorkspaceStatus) {
        self.status = status;
        self.progress.action = None;
    }

    fn advance(mut self, action: Action, evidence: Evidence, chats: Chats) -> Option<(Self, Option<Risks>)> {
        let phase = match (action.phase, evidence) {
            (Phase::Checking, Evidence::Inspected { files_at_risk }) => {
                if files_at_risk || !chats.at_risk.is_empty() {
                    self.finish(WorkspaceStatus::Ready);
                    return Some((self, Some(Risks { files: files_at_risk, work: chats.at_risk })));
                }
                Phase::ClosingAdmission
            }
            (Phase::ClosingAdmission, Evidence::AdmissionClosed) => Phase::Stopping,
            (Phase::Stopping, Evidence::Drained) => {
                if self.setup == SetupStatus::Running {
                    self.setup = SetupStatus::Failed { code: None };
                    self.progress.setup = None;
                }
                if chats.unsettled { Phase::Recording } else { Phase::Script }
            }
            (Phase::Script, Evidence::ScriptEnded { succeeded }) => {
                if succeeded || action.confirmed {
                    Phase::Verifying
                } else {
                    Phase::Reopening
                }
            }
            (Phase::Verifying, Evidence::Verified) => Phase::Removing,
            (Phase::Removing, Evidence::RemovalConfirmed) | (Phase::Restoring, Evidence::RestoreFailed) => {
                self.finish(WorkspaceStatus::Archived);
                return Some((self, None));
            }
            (Phase::ClosingAdmission | Phase::Verifying | Phase::Removing, Evidence::Blocked) => Phase::Reopening,
            // Checking closes nothing, so there's nothing to reopen.
            (Phase::Checking, Evidence::Blocked) | (Phase::Reopening, Evidence::Usable) => {
                self.finish(WorkspaceStatus::Ready);
                return Some((self, None));
            }
            (Phase::Restoring, Evidence::Restored) => {
                self.finish(WorkspaceStatus::Ready);
                self.start_setup();
                return Some((self, None));
            }
            _ => return None,
        };
        self.progress.action = Some(Action { phase, ..action });
        Some((self, None))
    }
}
