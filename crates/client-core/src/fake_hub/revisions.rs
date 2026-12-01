//! A record its test gave no revision is served at [`MADE`], since 0 is no record's revision and a client wouldn't take
//! it.

use protocol::model::{Observation, Rev};

use super::world::World;

pub(super) const MADE: Rev = Rev::new(1);

impl World {
    pub fn rev(&mut self) -> Rev {
        let records = self.stamped().into_iter().map(|rev| *rev).max().unwrap_or(MADE);
        self.observations.iter().map(Observation::rev).fold(records, Rev::max)
    }

    /// The revision after the newest, for a change a test hands client-core after the world is served, so no list it
    /// sends takes the change back.
    pub fn after(&mut self) -> Rev {
        Rev::new(self.rev().get() + 1)
    }

    pub(super) fn after_listed(&self) -> Rev {
        Rev::new(self.listed_at.get() + 1)
    }

    pub(super) fn stamped(&mut self) -> Vec<&mut Rev> {
        let mut revs: Vec<&mut Rev> = Vec::new();
        revs.extend(self.repos.iter_mut().map(|record| &mut record.rev));
        revs.extend(self.workspaces.iter_mut().map(|record| &mut record.rev));
        revs.extend(self.sessions.iter_mut().map(|record| &mut record.rev));
        revs.extend(self.subagents.values_mut().flatten().map(|record| &mut record.rev));
        revs.extend(self.proposals.values_mut().flatten().map(|record| &mut record.rev));
        revs.extend(self.replies_heard.values_mut().flatten().map(|record| &mut record.rev));
        revs.extend(self.comments.values_mut().flatten().map(|record| &mut record.rev));
        revs.extend(self.accounts.iter_mut().map(|record| &mut record.rev));
        revs.extend(self.github_accounts.iter_mut().map(|record| &mut record.rev));
        revs.extend(self.github_sign_ins.iter_mut().map(|record| &mut record.rev));
        revs.extend(self.github_apps.iter_mut().map(|record| &mut record.rev));
        revs.extend(self.tool_servers.iter_mut().map(|record| &mut record.rev));
        revs.extend(self.terminals.iter_mut().map(|(record, _)| &mut record.rev));
        revs.extend(self.model_lists.iter_mut().map(|record| &mut record.rev));
        revs.extend(self.hub_update.iter_mut().map(|record| &mut record.rev));
        for rev in &mut revs {
            if **rev == Rev::default() {
                **rev = MADE;
            }
        }
        revs
    }
}
