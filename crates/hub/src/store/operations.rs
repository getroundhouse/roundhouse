//! One receipt per committed operation. The primary key also rules out a second commit if the first task
//! was cancelled while its blocking write was still running. Keep record IDs so a retry sees later edits
//! and deletions, and so deleting a comment or a draft leaves no copy of its text here.

use protocol::model::{CommentId, FollowId, ProjectId, ProposalId, SessionId, WorkspaceId};
use rusqlite::{OptionalExtension as _, Transaction, params};
use serde::{Deserialize, Serialize};

use super::{ByColumn, Columns, Store, StoreError, columns, lock};

columns! {
    struct Receipt { input, result }
}

#[derive(Clone, Copy)]
pub(crate) struct Operation {
    pub(crate) id: [u8; 32],
    pub(crate) input: [u8; 32],
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Saved {
    Comment(CommentId),
    Deleted,
    Project(ProjectId),
    Added(ProjectId),
    Workspace(WorkspaceId),
    Session(SessionId),
    Draft,
    Sent(protocol::model::Seq),
    Queued(SessionId),
    FollowedChat(SessionId, FollowId),
    FollowedMessage(protocol::model::ClientMessageId, FollowId),
    Message(protocol::model::ClientMessageId),
    Proposal(ProposalId),
    Follow(FollowId),
}

pub(crate) enum Previous {
    New,
    Same(Saved),
    Conflict,
}

tokio::task_local! {
    // Scoped to the handler, never inherited by background work it starts.
    static CURRENT: Operation;
}

impl Operation {
    pub(crate) fn current() -> Option<Self> {
        CURRENT.try_with(|op| *op).ok()
    }

    /// A chat consumes commands on its own task, after the original caller may have disconnected.
    pub(crate) async fn resume<T>(operation: Option<Self>, work: impl Future<Output = T>) -> T {
        match operation {
            Some(operation) => operation.run(work).await,
            None => work.await,
        }
    }

    pub(crate) fn run<T>(self, work: impl Future<Output = T>) -> impl Future<Output = T> {
        CURRENT.scope(self, work)
    }
}

/// The store runs on a blocking thread. Pass the operation only for the duration of this closure.
pub(crate) fn on_writer<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let operation = Operation::current();
    move || match operation {
        Some(op) => CURRENT.sync_scope(op, work),
        None => work(),
    }
}

impl Store {
    fn cutoff(&self) -> i64 {
        self.clock.now_ms().saturating_sub(i64::try_from(protocol::rpc::RETRY_WINDOW.as_millis()).unwrap_or(i64::MAX))
    }

    pub(crate) fn previous(&self, op: Operation) -> Result<Previous, StoreError> {
        let conn = lock(&self.reader);
        let columns = Receipt::at(0);
        let entry = conn
            .query_row(
                &format!("SELECT {} FROM rpc_operations WHERE id = ?1 AND completed_at_ms > ?2", Receipt::LIST),
                params![op.id, self.cutoff()],
                |row| Ok((row.at::<Vec<u8>>(columns.input)?, row.at::<String>(columns.result)?)),
            )
            .optional()?;
        match entry {
            None => Ok(Previous::New),
            Some((hash, _)) if hash != op.input => Ok(Previous::Conflict),
            Some((_, result)) => Ok(Previous::Same(serde_json::from_str(&result)?)),
        }
    }

    /// Only the transaction that makes the change calls this. A failed insert rolls the change back.
    pub(super) fn commit_rpc(&self, tx: Transaction<'_>, saved: impl FnOnce() -> Saved) -> Result<(), StoreError> {
        if let Some(op) = Operation::current() {
            tx.execute("DELETE FROM rpc_operations WHERE completed_at_ms <= ?", [self.cutoff()])?;
            tx.execute(
                "INSERT INTO rpc_operations (id, input, result, completed_at_ms) VALUES (?1, ?2, ?3, ?4)",
                params![op.id, op.input, serde_json::to_string(&saved())?, self.clock.now_ms()],
            )?;
        }
        Ok(tx.commit()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::Clock;
    use crate::store::tests::store_with_session;

    #[test]
    fn a_failed_receipt_rolls_back_the_edit_and_expiry_starts_at_commit() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = store_with_session(dir.path());
        let clock = Clock::fixed(1);
        store.clock = clock.clone();
        let op = Operation { id: [1; 32], input: [2; 32] };
        let project = "r".into();
        let change = |name| CURRENT.sync_scope(op, || store.rename_project(&project, name));
        change("first").unwrap();
        assert!(change("second").is_err());
        assert_eq!(store.get_project(&project).unwrap().name, "first");
        clock.advance(7 * 24 * 60 * 60 * 1000 - 1);
        assert!(matches!(store.previous(op).unwrap(), Previous::Same(Saved::Project(_))));
        clock.advance(1);
        assert!(matches!(store.previous(op).unwrap(), Previous::New));
        change("second").unwrap();
        assert_eq!(store.get_project(&project).unwrap().name, "second");
    }

    #[test]
    fn the_receipt_for_a_workspace_waits_until_it_is_ready() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let op = Operation { id: [3; 32], input: [4; 32] };
        let mut workspace = protocol::fixtures::workspace("birch");
        workspace.status = protocol::model::WorkspaceStatus::Creating;
        let placement = crate::store::WorkspacePlacement::local_checkout("/repo");
        CURRENT.sync_scope(op, || store.insert_workspace(&workspace, &placement, None)).unwrap();
        assert!(matches!(store.previous(op).unwrap(), Previous::New));
        CURRENT.sync_scope(op, || store.workspace_ready(&workspace.id, "/birch", &workspace.branch, "main")).unwrap();
        assert!(matches!(store.previous(op).unwrap(), Previous::Same(Saved::Workspace(id)) if id == workspace.id));
    }
}
