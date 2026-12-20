//! The chip a workspace or a chat is drawn as wherever it's named, from what the client holds of it now, with the mark
//! the sidebar and a chat's tab show. Its records are in the `Snapshot` already, so nothing is asked of the hub for it.

use client_core::follows::Subject;
use client_core::records::Snapshot;
use gpui_kit::{App, ElementId, SharedString};
use look::{ChipKind, ChipSize, Signal, Work};
use protocol::model::{ProjectId, ProposalId, SessionId, WorkspaceId, WorkspaceStatus};

use crate::{chat_signal, recorded_work, workspace_signal};

/// A workspace opens on its usual chat. A chat link chooses that chat even if another was used more recently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    Project(ProjectId),
    Workspace(WorkspaceId),
    Chat(WorkspaceId, SessionId),
    Proposal(WorkspaceId, SessionId, LinkedProposal),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedProposal {
    pub id: ProposalId,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Opening(Destination),
    Creating,
    Gone(&'static str),
}

/// What a workspace's or a chat's chip shows, which a place keeps to draw it again only once this changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveChip {
    link: Link,
    name: SharedString,
    signal: Signal,
    work: Work,
}

impl LiveChip {
    /// `None` for one the client doesn't hold. Its mark is the sidebar's: what the most active of its open chats is
    /// doing, in its pull request's colour.
    pub fn of_workspace(records: &Snapshot, id: &WorkspaceId) -> Option<Self> {
        let workspace = records.workspace(id)?;
        let creating = workspace.status == WorkspaceStatus::Creating;
        Some(Self {
            link: if creating { Link::Creating } else { Link::Opening(Destination::Workspace(id.clone())) },
            name: workspace.label().to_string().into(),
            signal: if creating { Signal::SettingUp } else { workspace_signal(workspace, records.sessions(id)) },
            work: recorded_work(&records.workspace_pull_request(id)),
        })
    }

    /// `None` for one the client doesn't hold. Its mark is its tab's, grey, since a pull request is its workspace's.
    pub fn of_chat(records: &Snapshot, id: &SessionId) -> Option<Self> {
        let session = records.session(id)?;
        Some(Self {
            link: Link::Opening(Destination::Chat(session.workspace_id.clone(), id.clone())),
            name: session.label().to_string().into(),
            signal: chat_signal(session),
            work: Work::NoPr,
        })
    }

    /// Pull requests have their own chips, which ask the hub for their standing.
    pub fn of_subject(records: &Snapshot, subject: &Subject) -> Option<Self> {
        let missing = |name: &str, why| Self {
            link: Link::Gone(why),
            name: name.to_string().into(),
            signal: Signal::Idle,
            work: Work::NoPr,
        };
        Some(match subject {
            Subject::Workspace(id) => Self::of_workspace(records, id)
                .unwrap_or_else(|| missing("Workspace", "This workspace is no longer available")),
            Subject::Chat(id) => {
                Self::of_chat(records, id).unwrap_or_else(|| missing("Chat", "This chat is no longer available"))
            }
            Subject::Gone(name) => missing(name, "This workspace couldn’t be created"),
            Subject::PullRequests(_) => return None,
        })
    }

    pub fn destination(&self) -> Option<&Destination> {
        match &self.link {
            Link::Opening(target) => Some(target),
            Link::Creating | Link::Gone(_) => None,
        }
    }

    /// Its title, as the chip shows it.
    pub fn name(&self) -> &SharedString {
        &self.name
    }

    pub(super) fn inline(&self) -> look::Chip {
        look::chip(ChipKind::WorkspaceOrChat, ChipSize::Small, self.name.clone()).doing(self.signal, self.work)
    }

    pub fn chip(&self, id: ElementId, go: impl Fn(Destination, &mut App) + 'static) -> look::Chip {
        let chip =
            look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, self.name.clone()).doing(self.signal, self.work);
        match &self.link {
            Link::Opening(target) => {
                let target = target.clone();
                chip.on_click(id, move |cx| go(target.clone(), cx))
            }
            Link::Creating => chip,
            Link::Gone(why) => chip.unresolved(id, *why),
        }
    }
}

#[cfg(test)]
mod tests {
    use client_core::records::HubRecords;
    use look::{Signal, Work};
    use protocol::client::HubNotice;
    use protocol::model::{
        Local, Observation, Observed, OwnPullRequest, OwnPullRequestSaid, OwnSummary, PrState, Record, Rev, Session,
        SessionStatus, SetupStatus, Title, Workspace,
    };

    use super::{Destination, LiveChip};

    #[test]
    fn a_workspace_has_the_setup_mark_during_creation_but_opens_only_once_ready() {
        use protocol::model::WorkspaceStatus;
        let mut held = HubRecords::default();
        let workspace = Workspace { status: WorkspaceStatus::Creating, ..protocol::fixtures::workspace("w") };
        let id = workspace.id.clone();
        held.apply_record(Record::Workspace(workspace.clone()));
        let chip = LiveChip::of_workspace(&held.snapshot(), &id).unwrap();
        assert_eq!((chip.signal, chip.destination()), (Signal::SettingUp, None));

        let ready = Workspace {
            status: WorkspaceStatus::Ready,
            setup: SetupStatus::Running,
            rev: Rev::new(workspace.rev.get() + 1),
            ..workspace
        };
        held.apply_record(Record::Workspace(ready));
        let chip = LiveChip::of_workspace(&held.snapshot(), &id).unwrap();
        assert_eq!(chip.signal, Signal::SettingUp);
        assert_eq!(chip.destination(), Some(&Destination::Workspace(id)));
    }

    fn merged(workspace: &str) -> HubNotice {
        let mut own = OwnPullRequest { pull_request: protocol::fixtures::pull_request(7), local: Local::default() };
        own.pull_request.summary.said.state = PrState::Merged;
        let said = OwnPullRequestSaid { pull_request: Some(OwnSummary::of(&own)) };
        let observed = Observed::Current { value: said };
        HubNotice::Observation(Observation::WorkspacePullRequest {
            workspace_id: workspace.into(),
            pull_request: observed,
            rev: Rev::new(1),
        })
    }

    fn shown(chip: Option<LiveChip>) -> Option<(String, Signal, Work)> {
        chip.map(|chip| (chip.name.to_string(), chip.signal, chip.work))
    }

    #[test]
    fn a_workspaces_and_a_chats_chip_show_their_names_and_the_marks_their_records_give() {
        let mut held = HubRecords::default();
        let workspace =
            Workspace { title: Some(Title::typed("Move the parsers").unwrap()), ..protocol::fixtures::workspace("w") };
        let running = Session {
            title: Some(Title::typed("Split the JSON parser").unwrap()),
            status: SessionStatus::Running,
            ..protocol::fixtures::session("s")
        };
        held.apply_record(Record::Workspace(workspace.clone()));
        held.apply_record(Record::Session(running.clone()));
        held.apply_notice(merged("w"));
        let records = held.snapshot();

        let chat = shown(LiveChip::of_chat(&records, &"s".into()));
        let of_workspace = shown(LiveChip::of_workspace(&records, &"w".into()));

        assert_eq!(chat, Some(("Split the JSON parser".into(), Signal::Working, Work::NoPr)));
        assert_eq!(of_workspace, Some(("Move the parsers".into(), Signal::Working, Work::Merged)));
        let idle = Session { status: SessionStatus::Idle, rev: Rev::new(running.rev.get() + 1), ..running };
        let setting_up = Workspace { setup: SetupStatus::Running, rev: Rev::new(workspace.rev.get() + 1), ..workspace };
        held.apply_record(Record::Session(idle));
        held.apply_record(Record::Workspace(setting_up));
        let records = held.snapshot();
        assert_eq!(shown(LiveChip::of_chat(&records, &"s".into())).map(|(_, signal, _)| signal), Some(Signal::Idle));
        let of_workspace = shown(LiveChip::of_workspace(&records, &"w".into()));
        assert_eq!(of_workspace.map(|(_, signal, _)| signal), Some(Signal::SettingUp), "as its records change");
        assert_eq!(LiveChip::of_chat(&records, &"gone".into()), None, "one the client doesn't hold");
    }
}
