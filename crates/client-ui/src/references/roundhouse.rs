use client_core::records::Snapshot;
use gpui_kit::{ElementId, SharedString};
use protocol::client::listed::ProposalStanding;
use protocol::link::Link;
use protocol::model::{ChatId, ProjectId, WorkspaceId};

use crate::{Destination, LinkedProposal, LiveChip};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Resolved {
    Project { id: ProjectId, name: String },
    ChatOrWorkspace(LiveChip),
    Proposal { workspace: WorkspaceId, chat: ChatId, proposal: LinkedProposal, standing: look::ProposalStands },
    Missing(&'static str),
}

impl Resolved {
    /// None while the hub hasn't answered. A closed chat and an archived workspace still have records.
    pub(super) fn read(records: &Snapshot, link: &Link) -> Option<Self> {
        let chip = match link {
            Link::Project(id) => {
                return Some(match records.project(id) {
                    Some(project) => Self::Project { id: id.clone(), name: project.name.clone() },
                    None => Self::Missing("This project isn’t on this hub"),
                });
            }
            Link::Workspace(id) => LiveChip::of_workspace(records, id),
            Link::Chat(id) if records.chat_missing(id) => None,
            Link::Chat(id) => return LiveChip::of_chat(records, id).map(Self::ChatOrWorkspace),
            Link::Proposal(id) => {
                let Some(summary) = records.proposal_listing(id)?.summary.as_ref() else {
                    return Some(Self::Missing("This proposal isn’t on this hub"));
                };
                if records.chat_missing(&summary.chat_id) {
                    return Some(Self::Missing("This link leads nowhere on this hub"));
                }
                let chat = records.chat_reference(&summary.chat_id)?;
                let standing = match summary.standing {
                    ProposalStanding::Waiting => look::ProposalStands::Waiting,
                    ProposalStanding::Withdrawn => look::ProposalStands::Withdrawn,
                    ProposalStanding::Responded | ProposalStanding::Unknown => look::ProposalStands::Answered,
                };
                return Some(Self::Proposal {
                    workspace: chat.workspace_id.clone(),
                    chat: chat.id.clone(),
                    proposal: LinkedProposal { id: id.clone(), title: summary.title.clone() },
                    standing,
                });
            }
        };
        Some(chip.map_or(Self::Missing("This link leads nowhere on this hub"), Self::ChatOrWorkspace))
    }

    /// The transcript can explain a missing destination on hover. The composer owns its tokens’ interactions.
    pub(super) fn draw(self, link: &Link, words: &str, id: Option<ElementId>) -> look::Chip {
        match self {
            Self::Project { name, .. } => {
                let name = SharedString::from(name);
                look::chip(look::ChipKind::Folder, look::ChipSize::Small, name.clone()).label(name)
            }
            Self::ChatOrWorkspace(chip) => chip.inline(),
            Self::Proposal { proposal, standing, .. } => look::proposal_chip(standing, proposal.title),
            Self::Missing(why) => {
                let label = if Link::uses_scheme(words) {
                    match link {
                        Link::Project(_) => "Project not found",
                        Link::Workspace(_) => "Workspace not found",
                        Link::Chat(_) => "Chat not found",
                        Link::Proposal(_) => "Proposal not found",
                    }
                } else {
                    words
                };
                let chip = look::unresolved_chip(look::ChipSize::Small, label.to_owned());
                if let Some(id) = id { chip.unresolved(id, why) } else { chip }
            }
        }
    }

    pub(super) fn destination(self) -> Option<Destination> {
        match self {
            Self::Missing(_) => None,
            Self::Project { id, .. } => Some(Destination::Project(id)),
            Self::Proposal { workspace, chat, proposal, .. } => Some(Destination::Proposal(workspace, chat, proposal)),
            Self::ChatOrWorkspace(chip) => chip.destination().cloned(),
        }
    }
}
