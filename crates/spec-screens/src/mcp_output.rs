//! The same JSON in both fields, and a message that adds something to the data.

use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::McpContent;
use protocol::event::EventBody;
use protocol::fixtures::events::{first_turn, mcp, typed_result, user_prompt};
use serde_json::{Value, json};

pub const CALL: &str = "call/event/3/0";

pub fn workspace() -> Vec<EventBody> {
    let workspace = "roundhouse://workspace/023d8c4a-4455-4677-8899-aabbccddeeff";
    let data = json!({
        "workspace": workspace,
        "name": "oslo",
        "title": "Fix the station clock",
        "branch": "oslo/start",
        "pull_request": { "number": 42, "draft": false }
    });
    first_turn(
        user_prompt("Which branch has the clock fix?"),
        [
            mcp("msg", "get", "roundhouse", "get_workspace", json!({ "workspace": workspace })),
            answer("get", data.to_string(), data),
        ],
    )
}

pub fn stations() -> Vec<EventBody> {
    let text = "Showing 2 of 8 matches. Narrow the search or request the next page.";
    let data = json!({ "stations": ["North Park", "North Point"], "next_page": 2 });
    first_turn(
        user_prompt("Find stations starting with North."),
        [
            mcp("msg", "find", "timetable", "find_stations", json!({ "query": "North" })),
            answer("find", text.into(), data),
        ],
    )
}

fn answer(id: &str, text: String, data: Value) -> EventBody {
    let content = vec![McpContent::Text { text }];
    typed_result(id, CallOutput::Mcp { content, summary: None, structured: Some(data) }, false)
}
