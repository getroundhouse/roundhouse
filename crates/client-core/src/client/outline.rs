use protocol::client::log;
use protocol::model::{CompactionLine, PromptLine, SessionId};

use super::{Connection, Result};

impl Connection {
    /// Oldest first.
    pub fn session_prompt_list(&self, id: &SessionId) -> Result<Vec<PromptLine>> {
        Ok(self.call(log::SessionPromptList { id: id.clone() })?.prompts)
    }

    /// Each compaction that compacted, oldest first.
    pub fn session_compaction_list(&self, id: &SessionId) -> Result<Vec<CompactionLine>> {
        Ok(self.call(log::SessionCompactionList { id: id.clone() })?.compactions)
    }
}
