//! Three calls to the same tool between two different tools, each with its own result.
use protocol::event::EventBody;
use protocol::fixtures::events::{command, first_turn, mcp, mcp_said, printed, user_prompt};
use serde_json::json;

pub const GROUP: &str = "calls/event/5/0";
pub const MIDDLE: &str = "call/event/7/0";

pub fn workspaces() -> Vec<EventBody> {
    let mut events = first_turn(
        user_prompt("Which workspaces changed the clock?"),
        [command("branches", "list", "git branch --list", None), printed("list", "berlin\noslo\nporto")],
    );
    for (number, name, title) in [
        (1, "berlin", "Adjust platform labels"),
        (2, "oslo", "Fix the station clock"),
        (3, "porto", "Show the last departure"),
    ] {
        let address = format!("roundhouse://workspace/0{number}3d8c4a-4455-4677-8899-aabbccddeeff");
        let input = json!({"workspace": address});
        let answer = format!("{{\n  \"name\": \"{name}\",\n  \"title\": \"{title}\"\n}}");
        events.push(mcp(name, name, "roundhouse", "get_workspace", input));
        events.push(mcp_said(name, &answer, false));
    }
    let input = json!({"workspace": "roundhouse://workspace/023d8c4a-4455-4677-8899-aabbccddeeff"});
    events.push(mcp("diff", "diff", "roundhouse", "get_workspace_diff", input));
    events.push(mcp_said("diff", "src/clock.rs", false));
    events
}
