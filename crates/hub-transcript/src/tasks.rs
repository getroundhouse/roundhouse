use protocol::model::{SubagentId, ToolUseId};

use crate::{CallSite, Role, Task};

pub enum Association<'a> {
    Ignore,
    Conflict,
    Check(&'a ToolUseId, Role),
}

impl Task<'_> {
    /// A task ending and the reason for an agent's next turn can describe the same outcome.
    pub fn association<'a>(&'a self, prior: Option<&'a ToolUseId>, ended: bool) -> Association<'a> {
        let Some(id) = self.call.or(prior) else { return Association::Ignore };
        if prior.is_some_and(|old| old != id) {
            return Association::Conflict;
        }
        if ended || (prior.is_some() && !self.outcome) {
            return Association::Ignore;
        }
        Association::Check(id, if self.outcome { Role::Outcome } else { Role::Task })
    }

    pub fn agrees(&self, site: &CallSite, launched: Option<&SubagentId>) -> bool {
        if self.parent.is_some() && self.parent != site.document.as_ref() {
            return false;
        }
        self.child.is_none_or(|child| {
            if site.launch {
                launched.is_none_or(|id| id == child) && site.document.as_ref() != Some(child)
            } else {
                site.target.as_ref() == Some(child)
            }
        })
    }
}
