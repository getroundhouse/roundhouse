use protocol::client::projects::{ProjectList, Summary};
use tokio::sync::watch;

use super::super::{ByColumn, Columns, Scan, Store, StoreError, columns, current_rev, rev_of};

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
    pub(crate) fn project_summaries(&self, scan: &Scan) -> Result<ProjectList, StoreError> {
        let mut reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let tx = reader.transaction()?;
        let through = current_rev(&tx)?;
        let c = Names::at(0);
        let mut projects = Vec::new();
        // There is no project count limit. An SQL sort can read every row before the first cancellation check.
        {
            let mut statement =
                tx.prepare_cached(&format!("SELECT {} FROM projects WHERE archived IS NULL", Names::LIST))?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                if !scan.active() {
                    return Err(StoreError::ListExpired);
                }
                projects.push(Summary {
                    id: row.at::<String>(c.id)?.into(),
                    name: row.at(c.name)?,
                    revision: rev_of(row, c.rev)?,
                });
            }
        }
        tx.commit()?;
        drop(reader);
        projects.sort_unstable_by(Summary::by_name);
        Ok(ProjectList { through, projects })
    }
}
