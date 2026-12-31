use rrpc::{Apply, Error, Result};

use super::records::{Change, Reading, Removed, Snapshot, Update, Value};

impl Apply<Update> for Snapshot {
    fn validate(&self, through: u64) -> Result<()> {
        let belongs = |id: &crate::model::ChatId, rev| *id == self.chat_id && rev <= self.rev;
        if self.rev.get() != through
            || !self.subagents.iter().all(|v| belongs(&v.chat_id, v.rev))
            || !self.proposals.iter().all(|v| belongs(&v.chat_id, v.rev))
            || !self.open_questions.iter().all(|v| belongs(&v.chat_id, v.rev))
            || !self.replies_heard.iter().all(|v| belongs(&v.chat_id, v.rev))
            || !self.observations.iter().all(|v| belongs(&v.chat_id, v.rev))
        {
            return Err(Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, update: Update, through: u64) -> Result<()> {
        if through < self.rev.get() {
            return Err(Error::Malformed);
        }
        match update {
            Update::Replace(list) => {
                list.validate(through)?;
                if list.chat_id != self.chat_id {
                    return Err(Error::Malformed);
                }
                *self = list;
            }
            Update::Changed(change) => {
                let chat = match &change {
                    Change::Subagent(v) => &v.chat_id,
                    Change::Proposal(v) => &v.chat_id,
                    Change::OpenQuestion(v) => &v.chat_id,
                    Change::ReplyHeard(v) => &v.chat_id,
                    Change::Observation(v) => &v.chat_id,
                    Change::Removed { chat_id, .. } => chat_id,
                };
                if *chat != self.chat_id || change.rev().get() != through {
                    return Err(Error::Malformed);
                }
                self.rev = change.rev();
                match change {
                    Change::Subagent(v) => put(&mut self.subagents, v, |a, b| a.id == b.id),
                    Change::Proposal(v) => put(&mut self.proposals, *v, |a, b| a.id == b.id),
                    Change::OpenQuestion(v) => put(&mut self.open_questions, v, |a, b| a.question_id == b.question_id),
                    Change::ReplyHeard(v) => put(&mut self.replies_heard, v, |a, b| a.message == b.message),
                    Change::Observation(v) => put(&mut self.observations, v, |a, b| a.key() == b.key()),
                    Change::Removed { key, .. } => match key {
                        Removed::Subagent(id) => self.subagents.retain(|v| v.id != id),
                        Removed::OpenQuestion(id) => self.open_questions.retain(|v| v.question_id != id),
                        Removed::ReplyHeard(id) => self.replies_heard.retain(|v| v.message != id),
                        Removed::Context
                        | Removed::Goal
                        | Removed::Todos
                        | Removed::ToolServers
                        | Removed::Wait(_)
                        | Removed::Cache => {
                            self.observations.retain(|v| v.key() != key);
                        }
                    },
                }
            }
        }
        Ok(())
    }
}

impl Reading {
    /// Names it once it's removed.
    pub fn key(&self) -> Removed {
        self.value.key()
    }
}

fn put<T>(list: &mut Vec<T>, value: T, same: impl Fn(&T, &T) -> bool) {
    if let Some(old) = list.iter_mut().find(|old| same(old, &value)) {
        *old = value;
    } else {
        list.push(value);
    }
}

impl Value {
    fn key(&self) -> Removed {
        match self {
            Self::Context(_) => Removed::Context,
            Self::Goal(_) => Removed::Goal,
            Self::Todos(_) => Removed::Todos,
            Self::ToolServers(_) => Removed::ToolServers,
            Self::Wait(id, _) => Removed::Wait(id.clone()),
            Self::Cache(_) => Removed::Cache,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Rev;

    #[test]
    fn only_records_of_this_chat_through_the_announced_revision_are_accepted() {
        let mut first = Snapshot {
            chat_id: "s".into(),
            rev: Rev::new(4),
            subagents: vec![],
            proposals: vec![],
            open_questions: vec![],
            replies_heard: vec![],
            observations: vec![],
            starts: vec![],
        };
        let mut other = first.clone();
        other.chat_id = "other".into();
        assert_eq!(first.apply(Update::Replace(other), 4), Err(Error::Malformed));
        let mut sub = crate::fixtures::subagent("call");
        sub.rev = Rev::new(5);
        let mut ahead = first.clone();
        ahead.subagents.push(sub.clone());
        assert_eq!(ahead.validate(4), Err(Error::Malformed));
        let change = |v| Update::Changed(Change::Subagent(v));
        assert_eq!(first.apply(change(sub.clone()), 6), Err(Error::Malformed));
        first.apply(change(sub.clone()), 5).unwrap();
        sub.chat_id = "other".into();
        assert_eq!(first.apply(change(sub.clone()), 5), Err(Error::Malformed));
        ahead.rev = Rev::new(5);
        ahead.subagents = vec![sub];
        assert_eq!(first.apply(Update::Replace(ahead), 5), Err(Error::Malformed));
        let mut older = first.clone();
        older.rev = Rev::new(4);
        older.subagents.clear();
        assert_eq!(first.apply(Update::Replace(older), 4), Err(Error::Malformed));
        assert_eq!(first.rev, Rev::new(5));
        assert_eq!(first.subagents[0].chat_id, first.chat_id);
    }
}
