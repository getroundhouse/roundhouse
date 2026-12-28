use protocol::client::reader::ItemId;
use protocol::client::window::Waiting;
use protocol::model::{OpenApproval, Seq};

use super::batch::{Batch, STORED_LIMIT};
use super::index::{ReaderError, View};
use crate::store::{ByColumn, Columns, columns};

columns! { struct Recorded { open_approvals, retry_seq } }

impl View<'_> {
    /// The event that changes what waits changes the chat's record in the same commit, so this is as of `through` too.
    pub(super) fn waiting(&self) -> Result<Waiting, ReaderError> {
        // The chat asks for its subagents.
        if self.document.child.is_some() {
            return Ok(Waiting::default());
        }
        let c = Recorded::at(0);
        let (open, retry) = self
            .db
            .prepare_cached(&format!("SELECT {} FROM chats WHERE id=?", Recorded::LIST))?
            .query_row([self.document.chat.as_str()], |row| {
                Ok((row.at::<String>(c.open_approvals)?, row.at::<Option<u64>>(c.retry_seq)?.map(Seq::new)))
            })?;
        let open: Vec<OpenApproval> = serde_json::from_str(&open)?;
        let mut keys = open
            .iter()
            .filter_map(|asked| match self.get(ItemId { seq: asked.seq, member: 0 }) {
                Err(ReaderError::Missing) => None,
                found => Some(found),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut batch = Batch::default();
        batch.load(self, &mut keys, STORED_LIMIT)?;
        let requests = keys.into_iter().map(|key| batch.assemble(key, false)).collect::<Result<_, _>>()?;
        Ok(Waiting { requests, retry })
    }
}
