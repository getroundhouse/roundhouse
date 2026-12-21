use std::sync::Arc;
use std::time::{Duration, Instant};

use protocol::model::SessionId;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::execute;
use super::pages::{Pages, ReadKind};
use crate::Store;
use crate::catalog::catalog;

// Leave time for encoding and transport inside the worker's one-minute request timeout.
const DEADLINE: Duration = Duration::from_secs(30);
pub(super) const MAX_ROWS: usize = 100_000;
pub(super) const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryError {
    UnknownTable,
    Parameters,
    InvalidSql(&'static str),
    Disallowed,
    Busy,
    Timeout,
    TooLarge,
    RowTooLarge,
    UnsupportedType,
    Expired,
    Unavailable,
}

pub(super) fn limits() -> Value {
    json!({"timeout_ms": DEADLINE.as_millis(), "max_rows": MAX_ROWS, "max_bytes": MAX_BYTES})
}

struct Cancel(Arc<duckdb::InterruptHandle>);

impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.interrupt();
    }
}

impl Store {
    pub fn schema(&self, caller: &SessionId, table: Option<&str>, search: Option<&str>) -> Result<Value, QueryError> {
        let tables = catalog(table, search).ok_or(QueryError::UnknownTable)?;
        let mut result = Pages::new(ReadKind::Schema, json!({"version":1, "dialect":"DuckDB", "limits":limits()}))?;
        for table in tables {
            result.table(table)?;
        }
        self.results.lock().start(caller, result)
    }

    pub fn more(&self, caller: &SessionId, kind: ReadKind, cursor: &str) -> Result<Value, QueryError> {
        self.results.lock().more(caller, kind, cursor)
    }

    pub async fn query(&self, caller: &SessionId, sql: String, parameters: Vec<Value>) -> Result<Value, QueryError> {
        self.query_within(caller, sql, parameters, DEADLINE).await
    }

    pub(super) async fn query_within(
        &self,
        caller: &SessionId,
        sql: String,
        parameters: Vec<Value>,
        within: Duration,
    ) -> Result<Value, QueryError> {
        let permit = self.reader.clone().try_acquire_owned().map_err(|_| QueryError::Busy)?;
        let start = Instant::now();
        let result = tokio::time::timeout(within, async {
            let connection = self.connect().await?;
            let _cancel = Cancel(connection.interrupt_handle());
            let (reply, result) = oneshot::channel();
            // A cancelled future interrupts just its own connection. Keep the slot
            // until DuckDB actually stops, even if the caller has gone away.
            std::thread::Builder::new()
                .name("telemetry-reader".into())
                .spawn(move || {
                    let answer = execute::run(&connection, &sql, parameters, start, within, &reply);
                    drop(connection);
                    drop(permit);
                    let _ = reply.send(answer);
                })
                .map_err(|_| QueryError::Unavailable)?;
            result.await.map_err(|_| QueryError::Unavailable)?
        })
        .await
        .map_err(|_| QueryError::Timeout)??;
        self.results.lock().start(caller, result)
    }
}
