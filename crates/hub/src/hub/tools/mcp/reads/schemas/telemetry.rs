use serde_json::{Value, json};

use super::fields::{definition, described};
use crate::hub::tools::mcp::schema::{choices, object, positive};

fn string() -> Value {
    json!({"type":"string","minLength":1})
}

fn argument(description: &str) -> Value {
    described(json!({"type":"string","minLength":1,"pattern":r"\S"}), description)
}

fn cursor() -> Value {
    argument("Pass only the next_cursor from this tool. Omit all other arguments.")
}

fn next() -> Value {
    described(string(), "Pass as cursor on its own. Omitted on the final page.")
}

fn count() -> Value {
    json!({"type":"integer","minimum":0})
}

fn limits() -> Value {
    object(
        &["timeout_ms", "max_rows", "max_bytes"],
        json!({
            "timeout_ms":count(),"max_rows":count(),"max_bytes":count()
        }),
    )
}

fn list(items: Value) -> Value {
    let mut list = json!({"type":"array"});
    list["items"] = items;
    list
}

fn table() -> Value {
    object(
        &["name", "description", "retention", "coverage"],
        json!({
            "name":string(),"description":string(),
            "time_column":described(string(),"Primary time for investigation. The suffix gives the epoch unit."),
            "receipt_column":described(string(),"Hub receipt time if separately recorded."),
            "retention":described(string(),"Normal retention by receipt time. Volume pressure can shorten history."),
            "coverage":described(string(),"Known limitations and where to check for gaps."),
            "columns":list(object(&["name","type","description"], field())),
            "signals":list(signal()),
            "joins":list(object(&["table","keys","description"],json!({
                "table":string(),"keys":list(string()),
                "description":described(string(),"How the rows relate, including possible additional matches.")
            }))),
            "examples":list(described(string(),"Runnable read-only DuckDB SQL."))
        }),
    )
}

fn field() -> Value {
    json!({"name":string(),"type":described(string(),"DuckDB type."),"description":string(),"unit":string()})
}

fn signal() -> Value {
    let mut attribute = field();
    attribute["sql"] = described(string(), "Typed SQL expression. Missing keys and mismatched types return NULL.");
    object(
        &["kind", "name", "description", "predicate"],
        json!({
            "kind":choices(&["event","span","span_event","metric"]),
            "name":string(),"description":string(),
            "predicate":described(string(),"SQL condition selecting this signal in the table."),
            "unit":string(),"metric_kind":described(string(),"For example, gauge or histogram."),
            "attributes":list(object(&["name","type","description","sql"], attribute))
        }),
    )
}

pub(in crate::hub::tools::mcp::reads) fn catalog() -> Value {
    let mut input = object(
        &[],
        json!({
            "table":argument("Exact table name. With search, restrict matches to this table."),
            "search":argument("Literal substring in names or descriptions, ignoring case. Try recognition."),
            "cursor":cursor()
        }),
    );
    input["not"] = json!({"required":["cursor"],"anyOf":[{"required":["table"]},{"required":["search"]}]});
    definition(
        "get_telemetry_schema",
        "Get telemetry schema",
        "Discover telemetry known to this hub build and how to query it. Omit arguments for a table directory. \
         Describe one table or search known columns, events, spans, metrics and attributes by topic. \
         Use query_telemetry for observed values. A listed signal may have no rows. \
         Newer clients can send signals and attributes missing from this catalog.",
        input,
        object(
            &["version", "dialect", "tables", "limits"],
            json!({
                "version":described(positive(),"Revision of the catalog known to this hub build."),
                "dialect":{"type":"string","const":"DuckDB"},
                "tables":described(list(table()),"Definitions grouped by table. An empty list means no matches."),
                "limits":limits(),"next_cursor":next()
            }),
        ),
    )
}

fn result() -> Value {
    let column = object(&["name", "type"], json!({"name":string(),"type":described(string(),"DuckDB result type.")}));
    let cell = json!({"anyOf":[{"type":"null"},{"type":"boolean"},{"type":"number"},{"type":"string"},
        {"type":"array","items":{}},{"type":"object"}]});
    let warning = object(&["code", "message"], json!({"code":string(),"message":string(),"table":string()}));
    object(
        &["read_at", "columns", "rows", "total_rows", "elapsed_ms", "limits", "warnings"],
        json!({
            "read_at":described(json!({"type":"string","format":"date-time"}),"UTC time of the original snapshot, unchanged on subsequent pages."),
            "columns":list(column),
            "rows":described(list(list(cell)),"Arrays in column order. Large integers and exact decimals are strings. BLOB is hex. Lists and structs preserve nesting."),
            "total_rows":described(count(),"Full result count after SQL, before paging."),
            "elapsed_ms":described(count(),"Execution time of the original query."),
            "limits":limits(),
            "warnings":described(list(warning),"Hub-wide caveats. An empty list does not establish completeness."),
            "next_cursor":next()
        }),
    )
}

pub(in crate::hub::tools::mcp::reads) fn query() -> Value {
    let scalar = json!({"anyOf":[{"type":"null"},{"type":"boolean"},{"type":"string"},
        {"type":"integer","minimum":-9_007_199_254_740_991_i64,"maximum":9_007_199_254_740_991_i64},
        {"type":"number","not":{"type":"integer"}}]});
    let mut input = object(
        &[],
        json!({
            "sql":argument("One read-only DuckDB query against this hub’s telemetry. Use ? for each positional parameter."),
            "parameters":described(list(scalar),"Bind JSON scalars in order. For exact large integers use a string and ?::BIGINT. Use unhex(?) for hex IDs."),
            "cursor":cursor()
        }),
    );
    input["not"] = json!({"anyOf":[{"not":{"anyOf":[{"required":["cursor"]},{"required":["sql"]}]}},
        {"required":["cursor","sql"]},{"required":["cursor","parameters"]}]});
    definition(
        "query_telemetry",
        "Query telemetry",
        "Read telemetry retained across all projects on this hub. Use get_telemetry_schema for names and examples. \
         Start near the incident, filter by time and known IDs, and select only needed columns. Aggregate longer periods. \
         Check gaps before drawing conclusions. One query has 30 seconds, 100,000 rows and 16 MiB across all pages. \
         Narrow or aggregate if a limit is reached. Continue with cursor alone.",
        input,
        result(),
    )
}
