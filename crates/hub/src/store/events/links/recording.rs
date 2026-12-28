use hub_transcript::{CallSite, Evidence, Occurrence, Role, Task, visit};
use protocol::event::EventBody;
use protocol::model::{Seq, SessionId, SubagentId, TaskId};
use rusqlite::{Connection, params};

use crate::store::{StoreError, seq_column};

pub(super) struct Index<'a> {
    pub(super) db: &'a Connection,
    pub(super) session: &'a str,
    pub(super) source: Occurrence,
}

pub(in crate::store) fn record(
    db: &Connection,
    id: &SessionId,
    seq: Seq,
    document: Option<&SubagentId>,
    body: &EventBody,
) -> Result<(), StoreError> {
    visit(body, |member, evidence| {
        let index = Index { db, session: id.as_str(), source: Occurrence { seq, member } };
        match evidence {
            Evidence::Call(id, call) => index.add(id, &CallSite::new(index.source, document.cloned(), call)),
            Evidence::Result { id, task, denied } => {
                if let Some(call) = index.resolve(id)?
                    && let Some(at) = call.result(document, index.has(call.at, Role::Result)?)
                {
                    index.link(Some(at), Role::Result, None, None)?;
                    if denied {
                        index.denial(id, document)?;
                    }
                    if let Some(task) = task {
                        index.task(&Task {
                            id: task,
                            call: Some(id),
                            parent: document,
                            child: None,
                            outcome: false,
                        })?;
                    }
                }
                Ok(())
            }
            Evidence::Goal(blocked) => index.settle(blocked, "goal_blocked", Role::Goal),
            Evidence::Repeat(_) | Evidence::Tried(_) if document.is_some() => Ok(()),
            Evidence::Repeat(previous) => {
                index.settle(previous, "request_failed", Role::SaidIn)?;
                index.came_to_nothing_since(previous)
            }
            Evidence::Tried(started) => index.settle(started, "own_turn", Role::SaidIn),
            Evidence::Answer(asked, question) => index.answer(asked, question),
            Evidence::Command(id) => index.command(id),
            Evidence::Resolution(approval) => index.resolution(approval),
            Evidence::Dropped(id) => {
                if let Some(call) = index.resolve(id)?
                    && !index.has(call.at, Role::Dropped)?
                {
                    index.link(Some(call.at), Role::Dropped, None, None)?;
                }
                Ok(())
            }
            Evidence::Task(task) => index.task(&task),
            Evidence::Start(id, child) => index.start(id, &child),
            Evidence::End(child) => index.end(child),
        }
    })
}

impl Index<'_> {
    pub(super) fn link(
        &self,
        owner: Option<Occurrence>,
        role: Role,
        task: Option<&TaskId>,
        child: Option<&SubagentId>,
    ) -> Result<(), StoreError> {
        self.db
            .prepare_cached(
                "INSERT INTO transcript_sources
            (session_id, source_seq, source_member, role, seq, member, task, child) VALUES (?,?,?,?,?,?,?,?)",
            )?
            .execute(params![
                self.session,
                seq_column(self.source.seq),
                self.source.member,
                name(role),
                owner.map(|o| seq_column(o.seq)),
                owner.map(|o| o.member),
                task.map(TaskId::as_str),
                child.map(SubagentId::as_str)
            ])?;
        Ok(())
    }

    pub(super) fn has(&self, owner: Occurrence, role: Role) -> Result<bool, StoreError> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM transcript_sources INDEXED BY sources_of_item
            WHERE session_id=? AND seq=? AND member=? AND role=?)",
            )?
            .query_row(
                params![self.session, seq_column(owner.seq), owner.member, name(role)],
                crate::store::OneValue::read,
            )?)
    }
}

pub(in super::super) fn name(role: Role) -> &'static str {
    match role {
        Role::Result => "result",
        Role::Task => "task",
        Role::Outcome => "outcome",
        Role::Launch => "launch",
        Role::Restart => "restart",
        Role::Cause => "cause",
        Role::Report => "report",
        Role::Dropped => "dropped",
        Role::Resolution => "resolution",
        Role::Request => "request",
        Role::Denial => "denial",
        Role::Goal => "goal",
        Role::SaidIn => "said_in",
        Role::Answer => "answer",
        Role::Command => "command",
    }
}

pub(in super::super) fn role(value: &str) -> Option<Role> {
    [
        Role::Result,
        Role::Task,
        Role::Outcome,
        Role::Launch,
        Role::Restart,
        Role::Cause,
        Role::Report,
        Role::Dropped,
        Role::Resolution,
        Role::Request,
        Role::Denial,
        Role::Goal,
        Role::SaidIn,
        Role::Answer,
        Role::Command,
    ]
    .into_iter()
    .find(|r| name(*r) == value)
}
