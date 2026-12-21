use std::time::{Duration, Instant};

use duckdb::arrow::array::Array as _;
use duckdb::{Connection, params_from_iter};
use protocol::worker::reads::TARGET_ANSWER_BYTES;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::pages::{Pages, ReadKind};
use super::read::{MAX_ROWS, QueryError, limits};
use super::values;

// duckdb-rs prepares the last statement after executing every preceding
// statement. Parse the entire input as data before passing any of it to prepare.
// DuckDB's JSON serializer accepts only SELECT statements, including WITH.
fn check(connection: &Connection, sql: &str) -> Result<(), QueryError> {
    let (count, parser_error): (Option<u64>, bool) = connection
        .query_row(
            "SELECT CASE WHEN parsed->>'error' = 'false' THEN json_array_length(parsed, '$.statements') END AS statements,
                    coalesce(parsed->>'error_type' = 'parser', false) AS syntax_error
             FROM (SELECT json_serialize_sql(?) AS parsed)",
            [sql],
            |row| Ok((row.get("statements")?, row.get("syntax_error")?)),
        )
        .map_err(|_| QueryError::Unavailable)?;
    if parser_error || sql.contains('\0') {
        return Err(QueryError::InvalidSql("Check the DuckDB syntax. Use get_telemetry_schema for examples."));
    }
    if count != Some(1) {
        return Err(QueryError::Disallowed);
    }
    Ok(())
}

// The checks describe the store as a whole. An arbitrary join, subquery or
// aggregate cannot establish coverage for its own input.
fn snapshot(connection: &Connection) -> Result<(String, Vec<Value>), QueryError> {
    let sql = "SELECT strftime(now()::TIMESTAMP, '%Y-%m-%dT%H:%M:%S.%gZ') AS read_at,
        EXISTS (FROM telemetry_cutoffs WHERE routine_before_ms > 0 OR important_before_ms > 0) AS cut,
        EXISTS (FROM metric_gaps) OR EXISTS (FROM process_metrics WHERE role != 'hub' AND missed > 0)
            OR EXISTS (FROM process_metric_minutes WHERE role != 'hub' AND missed > 0) AS worker_gap,
        EXISTS (FROM process_metrics WHERE role = 'hub' AND missed > 0)
            OR EXISTS (FROM process_metric_minutes WHERE role = 'hub' AND missed > 0) AS hub_gap,
        EXISTS (FROM client_batches WHERE missed > 0) AS device_gap";
    connection
        .query_row(sql, [], |row| {
            let mut warnings = vec![];
            if row.get::<_, bool>("cut")? {
                warnings.push(json!({
                    "table":"telemetry_cutoffs", "code":"retention_cutoff",
                    "message":"The hub removed some telemetry early. Check the cutoff for your signal and receipt time."
                }));
            }
            if row.get::<_, bool>("worker_gap")? {
                warnings.push(json!({
                    "code":"worker_gap",
                    "message":"The hub observed skipped worker batches. Check missed in process_metrics and process_metric_minutes. A worker can report the reason in metric_gaps."
                }));
            }
            if row.get::<_, bool>("hub_gap")? {
                warnings.push(json!({
                    "code":"hub_gap",
                    "message":"Some readings for the hub process are missing. Check missed in process_metrics and process_metric_minutes."
                }));
            }
            if row.get::<_, bool>("device_gap")? {
                warnings.push(json!({
                    "table":"client_batches", "code":"device_gap",
                    "message":"The hub observed skipped device batches. Check client_batches for the device, producer and signal. Late batches can fill a gap."
                }));
            }
            Ok((row.get("read_at")?, warnings))
        })
        .map_err(|_| QueryError::Unavailable)
}

// Engine errors can include file paths and literal parameter values.
fn problem(error: &duckdb::Error) -> QueryError {
    let text = error.to_string();
    if text.contains("Permission Error") || text.contains("disabled by configuration") || text.contains("read-only") {
        return QueryError::Disallowed;
    }
    let help = if text.contains("Binder Error") || text.contains("Catalog Error") {
        "Check names and argument types with get_telemetry_schema. Qualify columns when joining tables."
    } else if text.contains("Conversion Error") {
        "Check types and casts. Use TRY_CAST to return NULL for values that cannot be converted."
    } else if text.contains("Out of Memory") {
        "DuckDB ran out of memory. Narrow the time range and select fewer columns."
    } else if text.contains("Unsupported") || text.contains("unsupported") {
        return QueryError::UnsupportedType;
    } else {
        "DuckDB couldn't run the query. Check the syntax and parameter types."
    };
    QueryError::InvalidSql(help)
}

pub(super) fn run(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
    start: Instant,
    within: Duration,
    reply: &oneshot::Sender<Result<Pages, QueryError>>,
) -> Result<Pages, QueryError> {
    let check_time = || {
        if start.elapsed() >= within || reply.is_closed() { Err(QueryError::Timeout) } else { Ok(()) }
    };
    check_time()?;
    connection.execute_batch(include_str!("../cpu.sql")).map_err(|_| QueryError::Unavailable)?;
    connection.execute_batch(include_str!("helpers.sql")).map_err(|_| QueryError::Unavailable)?;
    // The reader owns this connection for one request. Closing it ends
    // the snapshot even when a query is interrupted or a page won't fit.
    connection.execute_batch("BEGIN TRANSACTION READ ONLY").map_err(|_| QueryError::Unavailable)?;
    check(connection, sql)?;
    let (read_at, warnings) = snapshot(connection)?;
    let parameters = parameters.into_iter().map(values::parameter).collect::<Result<Vec<_>, _>>()?;
    check_time()?;
    let mut statement = connection.prepare(sql).map_err(|error| problem(&error))?;
    if statement.parameter_count() != parameters.len() {
        return Err(QueryError::Parameters);
    }
    check_time()?;
    // Read the executed types: a parameter's type may be unknown at prepare time.
    let schema = statement.stream_arrow(params_from_iter(parameters)).map_err(|error| problem(&error))?.get_schema();
    if schema.fields().len() > TARGET_ANSWER_BYTES / 2 {
        return Err(QueryError::RowTooLarge);
    }
    let columns = values::Columns::new(&statement, &schema)?;
    let mut pages = Pages::new(
        ReadKind::Query,
        json!({
            "read_at":read_at,"columns":columns.names(),"total_rows":MAX_ROWS,
            "elapsed_ms":within.as_millis(),"limits":limits(),"warnings":warnings,
        }),
    )?;
    while let Some(batch) = statement.step().map_err(|error| problem(&error))? {
        check_time()?;
        for i in 0..batch.len() {
            pages.push(&columns.row(&batch, i)?)?;
        }
    }
    check_time()?;
    pages.header["elapsed_ms"] = json!(start.elapsed().as_millis());
    pages.header["total_rows"] = json!(pages.count);
    Ok(pages)
}
