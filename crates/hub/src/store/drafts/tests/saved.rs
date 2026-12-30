use protocol::model::{ChatId, DecisionDraft, Draft};

use crate::store::{OneValue, Store, json_at, lock};

impl Store {
    pub(crate) fn draft(&self, chat: &ChatId) -> Draft {
        lock(&self.reader)
            .query_row("SELECT draft FROM chats WHERE id=?", [chat.as_str()], |row| json_at::<Draft>(row, OneValue))
            .unwrap()
            .unwrap_or_default()
    }

    pub(crate) fn decision_draft(&self, chat: &ChatId) -> Option<DecisionDraft> {
        lock(&self.reader)
            .query_row("SELECT decision_draft FROM chats WHERE id=?", [chat.as_str()], |row| json_at(row, OneValue))
            .unwrap()
    }
}
