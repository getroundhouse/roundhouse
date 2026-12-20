use std::collections::BTreeMap;

use protocol::client::github::MOST_REFERENCES_SHOWN;
use protocol::client::listed::Listed;
use protocol::client::subscriptions::{MOST_PROPOSALS_SHOWN, Subject};
use protocol::model::{Level, ProposalId, ReferenceAsk};

use crate::client::at_level::AtLevel;
use crate::records::HubRecords;

/// A chip that needs its own subscription while it is visible.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ChipKey {
    Github(ReferenceAsk),
    Proposal(ProposalId),
}

#[derive(Default)]
pub(in crate::client) struct ChipsShown {
    /// By ID, the order they were made in, so all they show is said in the same order each time.
    views: BTreeMap<u64, Vec<ChipKey>>,
}

impl ChipsShown {
    pub(super) fn add(&mut self, view: u64) {
        self.views.insert(view, Vec::new());
    }

    pub(super) fn show(&mut self, view: u64, chips: Vec<ChipKey>) {
        if let Some(shown) = self.views.get_mut(&view) {
            *shown = chips;
        }
    }

    pub(super) fn hide(&mut self, view: u64) {
        self.views.remove(&view);
    }

    /// Every chip every view shows, each once, but for those past the most a hub takes, which are those of the views
    /// made longest ago, since the newest is likeliest to be what's in front.
    pub(super) fn shown(&self) -> Vec<ChipKey> {
        let mut all = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let (mut github, mut proposals) = (MOST_REFERENCES_SHOWN, MOST_PROPOSALS_SHOWN);
        for chips in self.views.values().rev() {
            for chip in chips {
                let left = match chip {
                    ChipKey::Github(_) => &mut github,
                    ChipKey::Proposal(_) => &mut proposals,
                };
                if *left > 0 && seen.insert(chip) {
                    *left -= 1;
                    all.push(chip.clone());
                }
            }
        }
        all
    }
}

impl AtLevel for ChipKey {
    type Wanted = ChipsShown;

    const LISTED_BEFORE_ANSWER: bool = false;

    fn wanted(wanted: &ChipsShown) -> Vec<Self> {
        wanted.shown()
    }

    fn subject(self) -> Subject {
        match self {
            Self::Github(reference) => Subject::Reference { reference },
            Self::Proposal(id) => Subject::Proposal { id },
        }
    }

    fn level(self) -> Level {
        match self {
            Self::Github(reference) => Level::Reference { reference },
            Self::Proposal(id) => Level::Proposal { id },
        }
    }

    fn at(level: Level) -> Option<Self> {
        match level {
            Level::Reference { reference } => Some(Self::Github(reference)),
            Level::Proposal { id } => Some(Self::Proposal(id)),
            Level::Hub | Level::Workspace { .. } | Level::Session { .. } | Level::Terminal { .. } | Level::Unknown => {
                None
            }
        }
    }

    fn take_list(records: &mut HubRecords, listed: Listed) -> bool {
        match listed {
            Listed::Reference(observations) => records.apply_reference_list(observations),
            Listed::Proposal(listed) => records.apply_proposal_listing(listed),
            Listed::Hub(_) | Listed::Workspace(_) | Listed::Session(_) | Listed::Unknown => false,
        }
    }
}
