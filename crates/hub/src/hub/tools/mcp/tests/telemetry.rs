use hub_telemetry::testing::batch;
use protocol::client::telemetry::{Receipt, Signal};
use protocol::worker::reads::TARGET_ANSWER_BYTES;
use serde_json::{Value, json};

use super::reads::read;
use super::{Server, body, said, support};

const SCHEMA: &str = "get_telemetry_schema";
const QUERY: &str = "query_telemetry";

#[tokio::test]
async fn discover_an_attribute_before_the_first_batch_then_query_it_by_observation_time() {
    let server = Server::new();
    let overview = read(&server, SCHEMA, &json!({})).await;
    assert_eq!(overview["dialect"], "DuckDB");
    let directory = overview["tables"].as_array().unwrap();
    assert!(directory.iter().any(|t| t["name"] == "process_metrics"));
    assert!(directory.iter().all(|t| t.get("signals").is_none()));

    let hit = read(&server, SCHEMA, &json!({"table":"client_logs","search":"AUDIO_MS"})).await;
    let signals = hit["tables"][0]["signals"].as_array().unwrap();
    let progress = signals.iter().find(|s| s["name"] == "dictation.progress").unwrap();
    let field = progress["attributes"].as_array().unwrap().iter().find(|a| a["name"] == "audio_ms").unwrap();
    let sql = format!(
        "SELECT observed_ns, {} AS audio FROM client_logs WHERE {} AND observed_ns < ?::BIGINT",
        field["sql"].as_str().unwrap(),
        progress["predicate"].as_str().unwrap()
    );
    let args = json!({"sql":sql,"parameters":["1800000000000000001"]});
    let empty = read(&server, QUERY, &args).await;
    assert_eq!(empty["rows"], json!([]));
    assert_eq!(empty["columns"][1], json!({"name":"audio","type":"BIGINT"}));
    assert_eq!(empty["limits"], overview["limits"]);

    let later = 1_800_000_123_000;
    assert_eq!(
        server.hub.telemetry.client("device".into(), batch(Signal::Logs, 1), later, || true).await,
        Receipt::Committed
    );
    let page = read(&server, QUERY, &args).await;
    assert_eq!(page["rows"], json!([["1800000000000000000", 1200]]));
    assert_eq!(page["total_rows"], 1);
    assert_eq!(page["warnings"], json!([]));
}

#[tokio::test]
async fn either_tool_continues_with_only_the_cursor() {
    let server = Server::new();
    for (name, args) in [(SCHEMA, json!({"table":"client_logs"})), (QUERY, json!({"sql":"SELECT * FROM range(4000)"}))]
    {
        let mut page = read(&server, name, &args).await;
        let mut pages = 0;
        let mut rows = 0;
        let mut signals = Vec::new();
        loop {
            pages += 1;
            assert!(page.to_string().len() <= TARGET_ANSWER_BYTES);
            if name == QUERY {
                rows += page["rows"].as_array().unwrap().len();
            } else {
                assert_eq!(page["tables"][0]["name"], "client_logs");
                if let Some(list) = page["tables"][0]["signals"].as_array() {
                    signals.extend(list.iter().map(|s| s["name"].clone()));
                }
            }
            let Some(cursor) = page.get("next_cursor") else { break };
            page = read(&server, name, &json!({"cursor":cursor})).await;
        }
        assert!(pages > 1);
        if name == QUERY {
            assert_eq!(rows, 4000);
        } else {
            assert_eq!(signals.iter().filter(|s| **s == "dictation.stalled").count(), 1);
        }
    }
}

#[tokio::test]
async fn reject_invalid_requests_without_echoing_values() {
    let server = Server::new();
    for (name, args, code) in [
        (SCHEMA, json!({"search":" "}), "invalid_input"),
        (SCHEMA, json!({"project":"other"}), "invalid_input"),
        (SCHEMA, json!({"table":"absent"}), "unknown_table"),
        (SCHEMA, json!({"table":"client_logs","cursor":"expired"}), "invalid_input"),
        (QUERY, json!({"sql":"SELECT ?","parameters":[{}]}), "invalid_input"),
        (QUERY, json!({"sql":"SELECT ?","parameters":[9_007_199_254_740_992_i64]}), "invalid_input"),
        (QUERY, json!({"parameters":[]}), "invalid_input"),
        (QUERY, json!({"sql":"SELECT 1","cursor":"invalid"}), "invalid_input"),
        (QUERY, json!({"cursor":"expired"}), "result_expired"),
        (QUERY, json!({"sql":"SELECT ?::INTEGER","parameters":["private-value"]}), "invalid_sql"),
        (QUERY, json!({"sql":"SELECT 1; SET threads = 2"}), "disallowed_sql"),
    ] {
        let params = json!({"name":name,"arguments":args});
        let reply = server.forward(&crate::hub::new_id(), said(), &body("tools/call", &params)).await;
        let problem = support::problem(&reply["result"]);
        assert_eq!(problem["code"], code, "{problem}");
        assert!(!problem.to_string().contains("private-value"));
        assert!(problem["message"].is_string());
    }
    let none = read(&server, SCHEMA, &json!({"search":"not_an_instrument"})).await;
    assert_eq!(none["tables"], Value::Array(vec![]));
}
