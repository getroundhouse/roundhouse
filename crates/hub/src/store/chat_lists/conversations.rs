use protocol::client::voice::{ActiveConversations, VoiceChat};
use protocol::model::ClientDevice;
use tokio::sync::watch;

use super::super::{ByColumn, Columns, Scan, Store, StoreError, columns, required_json_at};

columns! {
    struct Voice { id, conversation, closed = "closed_at_ms IS NOT NULL" }
}

impl Store {
    pub(crate) fn watch_conversations(&self) -> watch::Receiver<()> {
        self.chat_reads.conversations.subscribe()
    }

    pub(in crate::store) fn conversations_changed(&self) {
        self.chat_reads.conversations.send_replace(());
    }

    pub(crate) fn active_conversations(&self, scan: &Scan) -> Result<ActiveConversations, StoreError> {
        let reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let sql = format!(
            "SELECT {} FROM chats INDEXED BY chats_in_conversation WHERE conversation IS NOT NULL ORDER BY id",
            Voice::LIST
        );
        let mut query = reader.prepare_cached(&sql)?;
        let mut rows = query.query([])?;
        let c = Voice::at(0);
        let mut chats = Vec::new();
        while let Some(row) = rows.next()? {
            scan.check()?;
            chats.push(VoiceChat {
                id: row.at::<String>(c.id)?.into(),
                device: required_json_at::<ClientDevice>(row, c.conversation)?.id,
                closed: row.at(c.closed)?,
            });
        }
        Ok(ActiveConversations { chats })
    }
}
