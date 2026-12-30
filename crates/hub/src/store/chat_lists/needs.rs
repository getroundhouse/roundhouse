use std::collections::BTreeMap;

use protocol::client::chat_lists::{ChatNeed, ChatNeeds};
use protocol::model::{ArchiveFilter, Rev, Title};
use tokio::sync::watch;

use super::super::scheduling::activity::{Activity, ActivityColumns, Phase, SOURCE};
use super::super::{ByColumn, Columns, Scan, Store, StoreError, columns, current_rev, rev_of, text_at};

columns! {
    struct Need {
        id = "c.id", workspace = "c.workspace_id", title = "c.title",
        unread = "c.unread_since", blocked = "c.blocked_since", status = "w.status",
        label = "coalesce(w.title, w.name)"
    }
}

impl Store {
    pub(crate) fn watch_needs(&self) -> watch::Receiver<()> {
        self.chat_reads.needs.subscribe()
    }

    pub(crate) fn needs_changed(&self) {
        self.chat_reads.needs.send_replace(());
    }

    pub(crate) fn chat_needs(&self, scan: &Scan) -> Result<ChatNeeds, StoreError> {
        let mut reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let tx = reader.transaction()?;
        let through = current_rev(&tx)?;
        let query = format!(
            "SELECT {}, {} {SOURCE} JOIN workspaces w ON w.id = c.workspace_id WHERE c.closed_at_ms IS NULL
             AND (c.unread_since > 0 OR c.blocked_since > 0) ORDER BY c.id",
            Need::LIST,
            ActivityColumns::LIST
        );
        let mut statement = tx.prepare_cached(&query)?;
        let mut rows = statement.query([])?;
        let mut chats = BTreeMap::new();
        let c = Need::at(0);
        while let Some(row) = rows.next()? {
            scan.check()?;
            if !ArchiveFilter::Hide.lists(text_at(row, c.status)?) {
                continue;
            }
            let unread = rev_of(row, c.unread)?;
            let blocked = rev_of(row, c.blocked)?;
            let block = (blocked != Rev::default()).then(|| Activity::from_row(row, Need::COUNT)).transpose()?;
            let waiting = block.as_ref().is_some_and(|a| a.phase == Phase::WaitingApproval);
            let stopped = block.as_ref().is_some_and(Activity::stopped_short);
            if !waiting && !stopped && unread == Rev::default() {
                continue;
            }
            chats.insert(
                row.at::<String>(c.id)?.into(),
                ChatNeed {
                    workspace: row.at::<String>(c.workspace)?.into(),
                    title: row.at::<Option<String>>(c.title)?.map(Title::stored),
                    unread_since: (unread != Rev::default()).then_some(unread),
                    waiting_since: waiting.then_some(blocked),
                    stopped_since: stopped.then_some(blocked),
                    workspace_label: row.at(c.label)?,
                },
            );
        }
        Ok(ChatNeeds { through, chats })
    }
}
