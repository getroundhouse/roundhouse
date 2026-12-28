use protocol::model::{ClientMessageId, SessionId};

use crate::scheduling::PromptRecord;
use crate::store::{Store, lock};

/// Has every write fail while `refused`.
pub(crate) fn refuse_writes(store: &Store, refused: bool) {
    lock(&store.writer).pragma_update(None, "query_only", refused).unwrap();
}

/// Has a prompt's disposition fail to change while `refused`, which is the last write that lets it go.
pub(crate) fn refuse_to_settle(store: &Store, refused: bool) {
    let change = if refused {
        "CREATE TRIGGER refused BEFORE UPDATE ON scheduled_prompts BEGIN SELECT RAISE(ABORT, 'refused'); END"
    } else {
        "DROP TRIGGER refused"
    };
    lock(&store.writer).execute_batch(change).unwrap();
}

/// Has a prompt's handoff to its worker fail to save while `refused`.
pub(crate) fn refuse_handoffs(store: &Store, refused: bool) {
    let change = if refused {
        "CREATE TRIGGER refused BEFORE INSERT ON scheduled_sessions WHEN NEW.handoff IS NOT NULL
         BEGIN SELECT RAISE(ABORT, 'refused'); END"
    } else {
        "DROP TRIGGER refused"
    };
    lock(&store.writer).execute_batch(change).unwrap();
}

impl Store {
    pub(crate) fn scheduled_prompt(&self, session: &SessionId, id: &ClientMessageId) -> Option<PromptRecord> {
        let mut reader = lock(&self.reader);
        let tx = reader.transaction().unwrap();
        crate::store::scheduling::rows::read_prompt(&tx, session, id).unwrap()
    }
}
