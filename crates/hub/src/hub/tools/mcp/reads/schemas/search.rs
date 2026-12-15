use protocol::find::Needle;
use protocol::worker::reads::MOST_HITS;
use serde_json::{Value, json};

use super::fields::{definition, described, project_filter, workspace_input};
use crate::hub::tools::mcp::schema::{choices, link, object, positive, text, timestamp};

pub(in crate::hub::tools::mcp::reads) fn search() -> Value {
    let kind = choices(&["prompt", "proposal_response", "reply"]);
    let from = choices(&["person", "agent"]);
    let cursor = object(&["at", "chat", "seq"], json!({"at":timestamp(),"chat":link("chat"),"seq":positive()}));
    let date = json!({"type":"string","format":"date-time"});
    let mut input = object(
        &["query"],
        json!({
            "query":{"type":"string","minLength":1,"maxLength":Needle::MOST_CHARS,
                     "description":"Literal text to find, ignoring case. Partial words and code identifiers work."},
            "project":project_filter(),
            "workspace":workspace_input(),
            "chat":described(link("chat"),"Choose at most one of project, workspace or chat."),
            "from":described(from.clone(),"Filter by who wrote the message. Other chats’ prompts and proposal replies count as agent."),
            "kind":kind,
            "since":described(date.clone(),"Include messages at or after this timestamp."),
            "until":described(date,"Include messages before this timestamp."),
            "before":described(cursor.clone(),"Repeat the query and filters with this cursor for the next page.")
        }),
    );
    input["not"] = json!({"anyOf":[
        {"required":["chat","workspace"]}, {"required":["project","chat"]}, {"required":["project","workspace"]}
    ]});
    let hit = object(
        &["workspace", "chat", "at", "kind", "from", "snippet", "get_transcript_before"],
        json!({
            "project":link("project"), "project_name":text(), "workspace":link("workspace"), "chat":link("chat"),
            "at":timestamp(), "kind":kind, "from":from,
            "snippet":{"type":"string","description":"Excerpt around the first match in this message."},
            "get_transcript_before":described(positive(),"Pass as before with this chat in get_transcript.")
        }),
    );
    definition(
        "search_transcript",
        "Search transcript",
        "Finds text in prompts, proposal responses and final replies across this hub, including closed chats and \
         archived workspaces. One hit per message, newest first. Excludes progress, thinking, tool calls and output. \
         To read the exchange, call get_transcript with the hit's chat and pass get_transcript_before as before.",
        input,
        object(&["hits"], json!({"hits":{"type":"array","items":hit,"maxItems":MOST_HITS},"before":cursor})),
    )
}
