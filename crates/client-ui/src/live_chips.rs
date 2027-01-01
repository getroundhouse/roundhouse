//! The chip a workspace or a chat is drawn as wherever it's named, from what the client holds of it now, with the mark
//! the sidebar and a chat's tab show. The view holds its references while showing the chips.

use std::rc::Rc;

use client_core::follows::Subject;
use client_core::records::Snapshot;
use gpui_kit::{App, ElementId, SharedString};
use look::{ChipKind, ChipSize, Signal, Work};
use protocol::model::{ChatId, ProjectId, ProposalId, WorkspaceId, WorkspaceStatus};

use crate::{chat_signal, recorded_work, workspace_signal};

/// A workspace opens on its usual chat. A chat link chooses that chat even if another was used more recently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    Project(ProjectId),
    Workspace(WorkspaceId),
    Chat(WorkspaceId, ChatId),
    Proposal(WorkspaceId, ChatId, LinkedProposal),
}

impl Destination {
    /// Its address, as it's written in a prompt or a reply.
    pub fn address(&self) -> protocol::link::Link {
        use protocol::link::Link;
        match self {
            Self::Project(id) => Link::Project(id.clone()),
            Self::Workspace(id) => Link::Workspace(id.clone()),
            Self::Chat(_, id) => Link::Chat(id.clone()),
            Self::Proposal(_, _, proposal) => Link::Proposal(proposal.id.clone()),
        }
    }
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
            signal: if creating { Signal::SettingUp } else { workspace_signal(workspace) },
            work: recorded_work(workspace),
        })
    }

    /// `None` for one the client doesn't hold. Its mark is its tab's, grey, since a pull request is its workspace's.
    pub fn of_chat(records: &Snapshot, id: &ChatId) -> Option<Self> {
        let chat = records.chat_reference(id)?;
        Some(Self {
            link: Link::Opening(Destination::Chat(chat.workspace_id.clone(), id.clone())),
            name: chat.label().to_string().into(),
            signal: chat_signal(chat.work),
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
            Subject::Workspace(_) if !records.workspaces_loaded() => return None,
            Subject::Workspace(id) => Self::of_workspace(records, id)
                .unwrap_or_else(|| missing("Workspace", "This workspace is no longer available")),
            Subject::Chat(id) if records.chat_missing(id) => missing("Chat", "This chat is no longer available"),
            Subject::Chat(id) => Self::of_chat(records, id)?,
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

    pub fn inline(&self) -> look::Chip {
        look::chip(ChipKind::WorkspaceOrChat, ChipSize::Small, self.name.clone()).doing(self.signal, self.work)
    }

    pub fn chip(&self, id: ElementId, go: impl Fn(Destination, &mut App) + 'static) -> look::Chip {
        let chip =
            look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, self.name.clone()).doing(self.signal, self.work);
        match &self.link {
            Link::Opening(target) => {
                let (target, go) = (target.clone(), Rc::new(go));
                let (shown, opens) = (target.clone(), go.clone());
                chip.on_click(id, move |cx| go(target.clone(), cx)).right_click_menu(move |menu, window, _| {
                    let (target, go) = (shown.clone(), opens.clone());
                    crate::roundhouse_link_rows(menu, &shown.address(), move |cx| go(target.clone(), cx), window)
                })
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
    use protocol::client::chat_lists::{Work as ChatWork, WorkspaceIndex, WorkspaceRow};
    use protocol::client::chat_references::Reference;
    use protocol::model::{Phase, Rev, SetupStatus, Title};

    use super::{Destination, LiveChip};

    fn list(held: &mut HubRecords, row: WorkspaceRow) {
        held.apply_workspaces(WorkspaceIndex { workspaces: vec![row.into()] }.into());
    }

    #[test]
    fn a_workspace_is_missing_only_once_the_directory_arrives() {
        let mut held = HubRecords::default();
        let subject = super::Subject::Workspace("w".into());
        assert_eq!(LiveChip::of_subject(&held.snapshot(), &subject), None);
        held.apply_workspaces(WorkspaceIndex { workspaces: Vec::new() }.into());
        let chip = LiveChip::of_subject(&held.snapshot(), &subject).unwrap();
        assert!(matches!(chip.link, super::Link::Gone(_)));
    }

    #[test]
    fn a_workspace_has_the_setup_mark_during_creation_but_opens_only_once_ready() {
        use protocol::model::WorkspaceStatus;
        let mut held = HubRecords::default();
        let workspace = WorkspaceRow { status: WorkspaceStatus::Creating, ..protocol::fixtures::workspace_row("w") };
        let id = workspace.id.clone();
        list(&mut held, workspace.clone());
        let chip = LiveChip::of_workspace(&held.snapshot(), &id).unwrap();
        assert_eq!((chip.signal, chip.destination()), (Signal::SettingUp, None));

        let ready = WorkspaceRow {
            status: WorkspaceStatus::Ready,
            setup: SetupStatus::Running,
            rev: Rev::new(workspace.rev.get() + 1),
            ..workspace
        };
        list(&mut held, ready);
        let chip = LiveChip::of_workspace(&held.snapshot(), &id).unwrap();
        assert_eq!(chip.signal, Signal::SettingUp);
        assert_eq!(chip.destination(), Some(&Destination::Workspace(id)));
    }

    fn shown(chip: Option<LiveChip>) -> Option<(String, Signal, Work)> {
        chip.map(|chip| (chip.name.to_string(), chip.signal, chip.work))
    }

    #[test]
    fn a_workspaces_and_a_chats_chip_show_their_names_and_the_marks_their_records_give() {
        let mut held = HubRecords::default();
        let mut workspace = WorkspaceRow {
            pull_request: Some(protocol::client::chat_lists::ListedPullRequest {
                number: 7.try_into().unwrap(),
                phase: Phase::Merged,
            }),
            title: Some(Title::typed("Move the parsers").unwrap()),
            ..protocol::fixtures::workspace_row("w")
        };
        let mut chat = protocol::fixtures::chat_reference("s");
        chat.title = Some(Title::typed("Split the JSON parser").unwrap());
        chat.work = ChatWork::Working;
        workspace.activity.working = 1;
        list(&mut held, workspace.clone());
        let reference = Reference::Found(chat.clone());
        held.apply_chip_references([(chat.id.clone(), reference.into())].into());
        let records = held.snapshot();

        let shown_chat = shown(LiveChip::of_chat(&records, &"s".into()));
        let of_workspace = shown(LiveChip::of_workspace(&records, &"w".into()));

        assert_eq!(shown_chat, Some(("Split the JSON parser".into(), Signal::Working, Work::NoPr)));
        assert_eq!(of_workspace, Some(("Move the parsers".into(), Signal::Working, Work::Merged)));
        chat.work = ChatWork::Idle;
        let setting_up =
            WorkspaceRow { setup: SetupStatus::Running, rev: Rev::new(workspace.rev.get() + 1), ..workspace };
        held.apply_chip_references([(chat.id.clone(), Reference::Found(chat).into())].into());
        list(&mut held, setting_up);
        let records = held.snapshot();
        assert_eq!(shown(LiveChip::of_chat(&records, &"s".into())).map(|(_, signal, _)| signal), Some(Signal::Idle));
        let of_workspace = shown(LiveChip::of_workspace(&records, &"w".into()));
        assert_eq!(of_workspace.map(|(_, signal, _)| signal), Some(Signal::SettingUp), "as its records change");
        assert_eq!(LiveChip::of_chat(&records, &"gone".into()), None, "one the client doesn't hold");
    }
}
