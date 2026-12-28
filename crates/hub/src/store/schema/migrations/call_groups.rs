//! How each item stands to the calls in a row around it.

use rusqlite::Transaction;

use crate::store::StoreError;
use crate::store::events::groups;

pub(super) fn note(tx: &Transaction<'_>) -> Result<(), StoreError> {
    // Empty ends a group, so an item nothing was noted of is never counted in one.
    tx.execute_batch("ALTER TABLE transcript_items ADD COLUMN in_group TEXT DEFAULT ''")?;
    groups::note_all(tx, None)
}
