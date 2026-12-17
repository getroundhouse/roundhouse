use std::io::Write as _;

use protocol::capability::conversation::HistoryItem;
use serde_json::{Value, json};
use tempfile::NamedTempFile;
use uuid::Uuid;

use crate::AgentError;

/// The CLI reads the linked messages after launch. The file belongs to the run, including a corrected launch.
pub(super) fn seed(history: &[HistoryItem], cwd: &str) -> Result<NamedTempFile, AgentError> {
    let failed = |e| AgentError::Failed(format!("couldn't prepare Claude's chat history: {e}"));
    let source = Uuid::new_v4().to_string();
    let mut file =
        tempfile::Builder::new().prefix(&source).rand_bytes(0).suffix(".jsonl").tempfile().map_err(failed)?;
    let mut parent: Option<String> = None;
    for item in history {
        for (role, block) in blocks(item) {
            let id = Uuid::new_v4().to_string();
            let mut message = json!({"role":role,"content":[block]});
            if role == "assistant" {
                message["type"] = json!("message");
                message["id"] = json!(format!("msg_{id}"));
                message["model"] = json!("history");
                message["stop_reason"] = json!(if block["type"] == "tool_use" { "tool_use" } else { "end_turn" });
                message["usage"] = json!({"input_tokens":0,"output_tokens":0});
            }
            let row = json!({"type":role,"message":message,"uuid":id,"parentUuid":parent,
                "sessionId":source,"isSidechain":false,"cwd":cwd,"userType":"external",
                "timestamp":jiff::Timestamp::now().to_string()});
            writeln!(file, "{row}").map_err(failed)?;
            parent = Some(id);
        }
    }
    Ok(file)
}

fn blocks(item: &HistoryItem) -> Vec<(&'static str, Value)> {
    match item {
        HistoryItem::User { text } => vec![("user", json!({"type":"text","text":text}))],
        HistoryItem::Assistant { text } => vec![("assistant", json!({"type":"text","text":text}))],
        HistoryItem::Tool { name, input, output, failed } => {
            let id = format!("toolu_{}", Uuid::new_v4().simple());
            let args = serde_json::from_str::<Value>(input).unwrap_or_else(|_| json!({"description":input}));
            vec![
                ("assistant", json!({"type":"tool_use","name":name,"id":id,"input":args})),
                ("user", json!({"type":"tool_result","tool_use_id":id,"content":output,"is_error":failed})),
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_forks_a_linked_transcript_with_native_tool_pairs_and_removes_it_on_drop() {
        let history = [
            HistoryItem::User { text: "check".into() },
            HistoryItem::Tool { name: "read".into(), input: "{}".into(), output: "notes".into(), failed: false },
            HistoryItem::Assistant { text: "done".into() },
        ];
        let file = seed(&history, "/work").unwrap();
        let path = file.path().to_owned();
        let source = std::fs::read_to_string(&path).unwrap();
        let rows: Vec<Value> = source.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(rows.len(), 4);
        assert!(rows[0]["parentUuid"].is_null());
        for pair in rows.windows(2) {
            assert_eq!(pair[0]["uuid"], pair[1]["parentUuid"]);
            assert_eq!(pair[0]["sessionId"], pair[1]["sessionId"]);
        }
        assert_eq!(rows[1]["message"]["content"][0]["type"], "tool_use");
        assert_eq!(rows[1]["message"]["content"][0]["id"], rows[2]["message"]["content"][0]["tool_use_id"]);
        assert_eq!(rows[2]["message"]["role"], "user");
        assert_eq!(rows[3]["message"]["role"], "assistant");
        drop(file);
        assert!(!path.exists());
    }
}
