//! One receipt per committed operation. The primary key also rules out a second commit if the first task
//! was cancelled while its blocking write was still running. Keep only record IDs where a retry reads
//! current state, so deleting a comment or a draft leaves no copy of its text here.

use std::time::Instant;

use parking_lot::MutexGuard;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{CommentId, FollowId, ProjectId, ProposalId, SessionId, WorkspaceId};
use rusqlite::{OptionalExtension as _, Transaction, params};
use serde::{Deserialize, Serialize};

use super::{ByColumn, Columns, Store, StoreError, columns, lock};

columns! {
    struct Receipt { input, result }
}

#[derive(Clone, Copy)]
pub(crate) struct Operation {
    id: [u8; 32],
    input: [u8; 32],
    confirming: Option<Pending>,
    issued_ms: Option<i64>,
}

/// What a retry can safely say while part of an operation is outside the database.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Pending {
    Control,
    StopAfterClose,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Saved {
    Comment(CommentId),
    Deleted,
    Unconfirmed(Pending),
    NeedsForce(String),
    ArchiveAfterTurn(WorkspaceId),
    Project(ProjectId),
    Rename(super::SavedRename),
    Switch(super::SavedSwitch),
    Added(ProjectId),
    /// External creations that survived a failed add have no project record to read back.
    Prepared(protocol::client::records::ProjectAddition),
    Workspace(WorkspaceId),
    Session(SessionId),
    Title(super::SavedTitle),
    Draft,
    Sent(protocol::model::Seq),
    Queued(SessionId),
    FollowedChat(SessionId, FollowId),
    FollowedMessage(protocol::model::ClientMessageId, FollowId),
    Message(protocol::model::ClientMessageId),
    Question(protocol::model::ApprovalId),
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
    pub(crate) fn new(id: [u8; 32], input: [u8; 32]) -> Self {
        Self { id, input, confirming: None, issued_ms: None }
    }

    /// A sender clock slightly ahead of the hub can keep retrying until seven days after issue.
    pub(crate) fn issued(mut self, issued_ms: u64) -> Self {
        self.issued_ms = Some(i64::try_from(issued_ms).unwrap_or(i64::MAX));
        self
    }

    pub(super) fn issued_ms(self) -> Option<i64> {
        self.issued_ms
    }

    /// The next commit can only finish the receipt saved before asking the worker.
    pub(crate) fn confirming(self, pending: Pending) -> Self {
        Self { confirming: Some(pending), ..self }
    }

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

/// One Client 7 edit, admitted on the writer while its original device is still registered.
pub(crate) struct Edit<'a> {
    pub operation: Operation,
    pub deadline: Instant,
    pub authorize: &'a dyn Fn() -> Result<(), ApiError>,
}

impl Store {
    /// Check access before both replay and mutation. Only a new commit can publish, outside the writer lock.
    pub(super) fn edit<R: Copy, P>(
        &self,
        edit: &Edit<'_>,
        save: fn(R) -> Saved,
        replay: impl FnOnce(&Transaction<'_>, Saved) -> Result<R, ApiError>,
        apply: impl FnOnce(&Transaction<'_>) -> Result<(R, Option<P>), ApiError>,
        publish: impl FnOnce(P),
    ) -> Result<Option<R>, ApiError> {
        let &Edit { operation, deadline, authorize } = edit;
        let Some(mut writer) = self.writer_until(Some(deadline)) else { return Ok(None) };
        let tx = writer.transaction().map_err(StoreError::from)?;
        authorize()?;
        match self.previous_on(&tx, operation)? {
            Previous::Same(saved) => return replay(&tx, saved).map(Some),
            Previous::Conflict => {
                return Err(ApiError::new(ErrorCode::Conflict, "That operation ID is already in use."));
            }
            Previous::New => self.check_expiry(operation)?,
        }
        let (result, change) = apply(&tx)?;
        self.commit_operation(tx, Some(operation), || save(result))?;
        drop(writer);
        if let Some(change) = change {
            publish(change);
        }
        Ok(Some(result))
    }

    /// A free writer can still be acquired after the blocking pool used up the budget.
    pub(super) fn writer_until(&self, deadline: Option<Instant>) -> Option<MutexGuard<'_, rusqlite::Connection>> {
        match deadline {
            None => Some(lock(&self.writer)),
            Some(until) => self.writer.try_lock_until(until).filter(|_| Instant::now() < until),
        }
    }

    /// The receipt could have expired in the queue. Never treat that as permission to edit again.
    pub(super) fn check_expiry(&self, operation: Operation) -> Result<(), ApiError> {
        if operation.issued_ms().is_some_and(|issued| issued <= self.cutoff()) {
            return Err(ApiError::new(ErrorCode::Unavailable, "The retry window expired."));
        }
        Ok(())
    }

    pub(super) fn cutoff(&self) -> i64 {
        self.clock.now_ms().saturating_sub(i64::try_from(protocol::rpc::RETRY_WINDOW.as_millis()).unwrap_or(i64::MAX))
    }

    pub(crate) fn previous(&self, op: Operation) -> Result<Previous, StoreError> {
        self.previous_on(&lock(&self.reader), op)
    }

    pub(super) fn previous_on(&self, conn: &rusqlite::Connection, op: Operation) -> Result<Previous, StoreError> {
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

    /// For a step with no other database change to commit with the receipt.
    pub(crate) fn save_control(&self, saved: Saved) -> Result<Saved, StoreError> {
        let mut conn = lock(&self.writer);
        self.commit_rpc(conn.transaction()?, || saved.clone())?;
        Ok(saved)
    }

    /// Only the transaction that makes the change calls this. A failed insert or confirmation rolls it back.
    pub(super) fn commit_rpc(&self, tx: Transaction<'_>, saved: impl FnOnce() -> Saved) -> Result<(), StoreError> {
        self.commit_operation(tx, Operation::current(), saved)
    }

    pub(super) fn commit_operation(
        &self,
        tx: Transaction<'_>,
        operation: Option<Operation>,
        saved: impl FnOnce() -> Saved,
    ) -> Result<(), StoreError> {
        if let Some(op) = operation {
            let result = serde_json::to_string(&saved())?;
            let now = self.clock.now_ms().max(op.issued_ms.unwrap_or(i64::MIN));
            if let Some(pending) = op.confirming {
                let previous = serde_json::to_string(&Saved::Unconfirmed(pending))?;
                let changed = tx.execute(
                    "UPDATE rpc_operations SET result = ?3, completed_at_ms = ?4
                     WHERE id = ?1 AND input = ?2 AND result = ?5",
                    params![op.id, op.input, result, now, previous],
                )?;
                if changed == 0 {
                    return Err(rusqlite::Error::QueryReturnedNoRows.into());
                }
            } else {
                tx.execute("DELETE FROM rpc_operations WHERE completed_at_ms <= ?", [self.cutoff()])?;
                tx.execute(
                    "INSERT INTO rpc_operations (id, input, result, completed_at_ms) VALUES (?1, ?2, ?3, ?4)",
                    params![op.id, op.input, result, now],
                )?;
            }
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
        let op = Operation::new([1; 32], [2; 32]);
        let project = "r".into();
        let change = |name| {
            let mut writer = lock(&store.writer);
            store.write_rename(writer.transaction().unwrap(), &project, name, Some(op))
        };
        change("first").unwrap();
        let waiting = store.project_changes();
        assert!(change("second").is_err());
        assert!(!waiting.has_changed().unwrap());
        assert_eq!(store.get_project(&project).unwrap().name, "first");
        clock.advance(7 * 24 * 60 * 60 * 1000 - 1);
        assert!(matches!(store.previous(op).unwrap(), Previous::Same(Saved::Project(_))));
        clock.advance(1);
        assert!(matches!(store.previous(op).unwrap(), Previous::New));
        change("second").unwrap();
        assert_eq!(store.get_project(&project).unwrap().name, "second");
    }

    #[test]
    fn a_sender_clock_ahead_of_the_hub_keeps_the_typed_receipt_through_its_retry_window() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = store_with_session(dir.path());
        let clock = Clock::fixed(1);
        store.clock = clock.clone();
        let op = Operation::new([1; 32], [2; 32]).issued(60_001);
        let mut writer = lock(&store.writer);
        let project = store.write_rename(writer.transaction().unwrap(), &"r".into(), "Alpha", Some(op)).unwrap();
        clock.advance(7 * 24 * 60 * 60 * 1000 + 59_999);
        let Previous::Same(Saved::Rename(saved)) = store.previous(op).unwrap() else { panic!() };
        assert_eq!(saved, crate::store::SavedRename::Renamed { name: "Alpha".into(), revision: project.rev });
        clock.advance(1);
        assert!(matches!(store.previous(op).unwrap(), Previous::New));
    }

    #[test]
    fn only_the_matching_confirmation_can_commit_a_live_edit_once() {
        use protocol::capability::settings::{Effort, Settings};

        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let id = "s".into();
        let op = Operation::new([1; 32], [2; 32]);
        let begin = || CURRENT.sync_scope(op, || store.save_control(Saved::Unconfirmed(Pending::Control)));
        let change = |operation, effort| {
            let settings = Settings { effort: Some(effort), ..Settings::default() };
            CURRENT.sync_scope(operation, || store.set_session_settings(&id, &settings, None))
        };
        let read = || store.get_session(&id).unwrap().session.effort;
        let before = read();
        begin().unwrap();
        assert!(begin().is_err());
        let different = Operation::new([1; 32], [3; 32]);
        assert!(change(different.confirming(Pending::Control), Effort::Low).is_err());
        assert!(change(op.confirming(Pending::StopAfterClose), Effort::Low).is_err());
        assert_eq!(read(), before);
        let confirming = op.confirming(Pending::Control);
        change(confirming, Effort::High).unwrap();
        assert!(matches!(store.previous(op).unwrap(), Previous::Same(Saved::Session(chat)) if chat == id));
        assert!(change(confirming, Effort::Low).is_err());
        assert_eq!(read(), Effort::High);
    }

    #[test]
    fn the_receipt_for_a_workspace_waits_until_it_is_ready() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let op = Operation::new([3; 32], [4; 32]);
        let mut workspace = protocol::fixtures::workspace("birch");
        workspace.status = protocol::model::WorkspaceStatus::Creating;
        let placement = crate::store::WorkspacePlacement::local_checkout("/repo");
        CURRENT.sync_scope(op, || store.insert_workspace(&workspace, &placement, None)).unwrap();
        assert!(matches!(store.previous(op).unwrap(), Previous::New));
        CURRENT.sync_scope(op, || store.workspace_ready(&workspace.id, "/birch", &workspace.branch, "main")).unwrap();
        assert!(matches!(store.previous(op).unwrap(), Previous::Same(Saved::Workspace(id)) if id == workspace.id));
    }
}
