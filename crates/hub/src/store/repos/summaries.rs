use protocol::client::projects::{ProjectAws, ProjectList, Summary};
use tokio::sync::watch;

use super::super::{ByColumn, Columns, Scan, Store, StoreError, columns, current_rev, json_at};

columns! {
    struct Summaries { id, name, aws_role }
}

impl Store {
    /// Register before the first read. Every change to membership, a name or a role wakes readers
    /// after commit. One wake can stand for any number of commits, including while paging the first list.
    pub(crate) fn project_changes(&self) -> watch::Receiver<()> {
        self.project_changes.subscribe()
    }

    pub(crate) fn say_projects_changed(&self) {
        self.project_changes.send_replace(());
    }

    /// All admitted devices see every project. Only these rows affect progress for this read, so
    /// revisions reserved for terminals or other in-memory data need no publication here.
    pub(crate) fn project_summaries(&self, scan: &Scan) -> Result<ProjectList, StoreError> {
        let mut reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let tx = reader.transaction()?;
        let through = current_rev(&tx)?;
        let c = Summaries::at(0);
        let mut projects = Vec::new();
        // There is no project count limit. An SQL sort can read every row before the first cancellation check.
        {
            let mut statement =
                tx.prepare_cached(&format!("SELECT {} FROM projects WHERE archived IS NULL", Summaries::LIST))?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                if !scan.active() {
                    return Err(StoreError::ListExpired);
                }
                projects.push(Summary {
                    id: row.at::<String>(c.id)?.into(),
                    name: row.at(c.name)?,
                    aws: Some(ProjectAws { role: json_at(row, c.aws_role)? }),
                });
            }
        }
        tx.commit()?;
        drop(reader);
        projects.sort_unstable_by(Summary::by_name);
        Ok(ProjectList { through, projects })
    }
}
