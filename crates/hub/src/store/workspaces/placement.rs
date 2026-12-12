use protocol::model::WorkspaceId;
use protocol::provider::WorkerEnvironment;
use protocol::worker::RepoSource;
use rusqlite::OptionalExtension;

use super::super::{At, Column, Columns, Store, StoreError, columns, json_at, lock};

/// Settled when a workspace is created, so later operations never ask the provider's program again or flip between a
/// checkout and a clone if the repository or provider changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePlacement {
    pub source: RepoSource,
    pub environment: WorkerEnvironment,
}

impl WorkspacePlacement {
    pub fn local_checkout(path: impl Into<String>) -> Self {
        Self { source: RepoSource::Checkout { path: path.into() }, environment: WorkerEnvironment::HUB_MACHINE }
    }
}

impl Store {
    pub fn workspace_placement(&self, id: &WorkspaceId) -> Result<WorkspacePlacement, StoreError> {
        columns! {
            struct PlacementColumns { repo_source, worker_environment }
        }
        let c = PlacementColumns::at(0);
        let conn = lock(&self.reader);
        let select = format!("SELECT {} FROM workspaces WHERE id = ?", PlacementColumns::LIST);
        conn.query_row(&select, [id.as_str()], |row| {
            let source = json_at::<RepoSource>(row, c.repo_source)?.ok_or_else(|| missing(c.repo_source))?;
            let environment = json_at::<WorkerEnvironment>(row, c.worker_environment)?
                .ok_or_else(|| missing(c.worker_environment))?;
            Ok(WorkspacePlacement { source, environment })
        })
        .optional()?
        .ok_or_else(|| StoreError::NotFound { kind: "workspace", id: id.to_string() })
    }
}

fn missing(column: Column) -> rusqlite::Error {
    column.unreadable(rusqlite::types::Type::Null, format!("missing {}", column.name()).into())
}
