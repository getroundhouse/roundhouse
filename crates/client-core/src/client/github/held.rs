use std::collections::BTreeMap;

use protocol::client::github::MOST_REFERENCES_SHOWN;
use protocol::client::listed::Listed;
use protocol::client::subscriptions::Subject;
use protocol::model::{Level, ReferenceAsk};

use crate::client::at_level::AtLevel;
use crate::records::HubRecords;

#[derive(Default)]
pub(in crate::client) struct GithubHeld {
    /// By ID, the order they were made in, so all they show is said in the same order each time.
    views: BTreeMap<u64, Vec<ReferenceAsk>>,
}

impl GithubHeld {
    pub(super) fn add(&mut self, view: u64) {
        self.views.insert(view, Vec::new());
    }

    pub(super) fn show(&mut self, view: u64, chips: Vec<ReferenceAsk>) {
        if let Some(shown) = self.views.get_mut(&view) {
            *shown = chips;
        }
    }

    pub(super) fn hide(&mut self, view: u64) {
        self.views.remove(&view);
    }

    /// Every chip every view shows, each once, but for those past the most a hub takes, which are those of the views
    /// made longest ago, since the newest is likeliest to be what's in front.
    pub(super) fn shown(&self) -> Vec<ReferenceAsk> {
        let mut all = Vec::new();
        for chips in self.views.values().rev() {
            for chip in chips {
                if !all.contains(chip) {
                    all.push(chip.clone());
                }
            }
        }
        all.truncate(MOST_REFERENCES_SHOWN);
        all
    }
}

impl AtLevel for ReferenceAsk {
    type Wanted = GithubHeld;

    const LISTED_BEFORE_ANSWER: bool = false;

    fn wanted(wanted: &GithubHeld) -> Vec<Self> {
        wanted.shown()
    }

    fn subject(self) -> Subject {
        Subject::Reference { reference: self }
    }

    fn level(self) -> Level {
        Level::Reference { reference: self }
    }

    fn at(level: Level) -> Option<Self> {
        match level {
            Level::Reference { reference } => Some(reference),
            Level::Hub | Level::Workspace { .. } | Level::Session { .. } | Level::Terminal { .. } | Level::Unknown => {
                None
            }
        }
    }

    fn take_list(records: &mut HubRecords, listed: Listed) -> bool {
        match listed {
            Listed::Reference(observations) => records.apply_reference_list(observations),
            Listed::Hub(_) | Listed::Workspace(_) | Listed::Session(_) | Listed::Unknown => false,
        }
    }
}
