use protocol::capability::conversation::HistoryItem;
use serde_json::{Value, json};

pub(super) fn items(history: &[HistoryItem]) -> Vec<Value> {
    let mut items = Vec::new();
    for (index, item) in history.iter().enumerate() {
        match item {
            HistoryItem::User { text } => items.push(json!({
                "type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]
            })),
            HistoryItem::Assistant { text } => items.push(json!({
                "type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]
            })),
            HistoryItem::Tool { name, input, output, failed } => {
                let id = format!("call_history_{index}");
                items.push(json!({"type":"function_call","call_id":id,"name":name,"arguments":input}));
                let result = if *failed { format!("Failed: {output}") } else { output.clone() };
                items.push(json!({"type":"function_call_output","call_id":id,"output":result}));
            }
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_messages_keep_their_roles_and_call_ids_match() {
        let history = [
            HistoryItem::User { text: "check".into() },
            HistoryItem::Tool { name: "read".into(), input: "{}".into(), output: "notes".into(), failed: false },
            HistoryItem::Assistant { text: "done".into() },
        ];
        let items = items(&history);
        assert_eq!(items[0]["content"][0]["type"], "input_text");
        assert_eq!(items[1]["type"], "function_call");
        assert_eq!(items[1]["arguments"], "{}");
        assert_eq!(items[1]["call_id"], items[2]["call_id"]);
        assert_eq!(items[2]["type"], "function_call_output");
        assert_eq!(items[2]["output"], "notes");
        assert_eq!(items[3]["role"], "assistant");
        assert_eq!(items[3]["content"][0]["type"], "output_text");
    }
}
