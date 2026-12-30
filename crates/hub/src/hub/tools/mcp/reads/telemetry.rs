use hub_telemetry::{QueryError, ReadKind};
use serde_json::{Value, json};

use super::input::{Input, invalid};
use crate::hub::tools::mcp::Caller;

pub(super) async fn read(caller: &Caller<'_>, input: &Input<'_>, kind: ReadKind) -> Result<Value, Value> {
    let store = &caller.hub.telemetry;
    let id = &caller.chat.chat_id;
    let text = |name| {
        let value = input.field::<&str>(name)?;
        if value.is_some_and(|text| text.trim().is_empty()) {
            return Err(invalid(name));
        }
        Ok(value)
    };
    if let Some(cursor) = text("cursor")? {
        input.only(&["cursor"])?;
        return store.more(id, kind, cursor).map_err(problem);
    }
    match kind {
        ReadKind::Schema => store.schema(id, text("table")?, text("search")?),
        ReadKind::Query => {
            let sql = text("sql")?.ok_or_else(|| {
                json!({
                    "code":"invalid_input", "field":"sql","message":"Supply one SQL query or a previous page’s cursor."
                })
            })?;
            let parameters = input.field::<Vec<Value>>("parameters")?.unwrap_or_default();
            store.query(id, sql.to_owned(), parameters).await
        }
    }
    .map_err(problem)
}

fn problem(error: QueryError) -> Value {
    let (code, message) = match error {
        QueryError::UnknownTable => {
            return json!({
                "code":"unknown_table","field":"table","message":"Omit table to list available tables, or try search."
            });
        }
        QueryError::Parameters => {
            return json!({
                "code":"invalid_input","field":"parameters",
                "message":"Bind one JSON scalar per ? in order. Pass large integers as decimal strings with a SQL cast."
            });
        }
        QueryError::InvalidSql(message) => return json!({"code":"invalid_sql","field":"sql","message":message}),
        QueryError::Disallowed => {
            ("disallowed_sql", "Use one read-only SELECT against hub telemetry. External access is disabled.")
        }
        QueryError::Busy => ("busy", "The telemetry reader is busy. Try again shortly."),
        QueryError::Timeout => ("timeout", "The query timed out. Use a shorter time range or a summary table."),
        QueryError::TooLarge => (
            "result_too_large",
            "The result exceeds 100,000 rows or 16 MiB. Narrow the time range or aggregate in SQL.",
        ),
        QueryError::RowTooLarge => {
            ("row_too_large", "One row or its column metadata exceeds a page. Select fewer columns or shorter values.")
        }
        QueryError::UnsupportedType => {
            ("unsupported_type", "A result type cannot be returned. Cast the column to VARCHAR.")
        }
        QueryError::Expired => {
            ("result_expired", "This result is unavailable. Repeat the original call to get a new snapshot.")
        }
        QueryError::Unavailable => ("telemetry_unavailable", "The hub couldn’t read telemetry. Try again later."),
    };
    json!({"code":code,"message":message})
}
