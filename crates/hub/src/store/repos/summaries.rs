use protocol::client::projects::{ProjectList, Summary};
use tokio::sync::watch;

use super::super::{ByColumn, Columns, Store, StoreError, columns, current_rev, lock, rev_of};

columns! {
    struct Names { id, name, rev }
}

impl Store {
    /// Register before the first read. Every membership or name change wakes readers under the writer
    /// after commit. One wake can stand for any number of commits, including while paging the first list.
    pub(crate) fn project_changes(&self) -> watch::Receiver<()> {
        self.project_changes.subscribe()
    }

    /// All admitted devices see every project. Only these rows affect progress for this read, so
    /// revisions reserved for terminals or other in-memory data need no publication here.
    pub(crate) fn project_summaries(&self) -> Result<ProjectList, StoreError> {
        let mut reader = lock(&self.reader);
        let tx = reader.transaction()?;
        let through = current_rev(&tx)?;
        let c = Names::at(0);
        let projects = tx
            .prepare_cached(&format!("SELECT {} FROM projects WHERE archived IS NULL ORDER BY name, id", Names::LIST))?
            .query_map([], |row| {
                Ok(Summary { id: row.at::<String>(c.id)?.into(), name: row.at(c.name)?, revision: rev_of(row, c.rev)? })
            })?
            .collect::<rusqlite::Result<_>>()?;
        tx.commit()?;
        Ok(ProjectList { through, projects })
    }
}
