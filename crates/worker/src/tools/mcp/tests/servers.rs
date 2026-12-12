//! What the browser's and the computer's servers share: each is separate from Roundhouse's, with only its own tools,
//! and each tool's hints follow from what it does by one rule.

use std::sync::Arc;

use protocol::worker::BrowserToolName;
use serde_json::{Value, json};

use super::legacy::{body, said};
use super::support::{answered_at, asks, caller, headers, offering_tasks};
use super::*;
use crate::tools::{browser, computer};

async fn at(served: Served, asks: &Arc<Asks>, headers: &Headers, body: &[u8]) -> Value {
    answered_at(served, asks, &caller(), headers, body).await.to_json()
}

/// Neither has tasks, so each says it has none, even to a client that offers them.
#[tokio::test]
async fn the_browser_and_the_computer_are_separate_servers_in_both_versions_with_only_their_tools_and_no_tasks() {
    let (asks, _) = asks();
    let init =
        body("initialize", &json!({ "protocolVersion": crate::tools::mcp::legacy::VERSION, "capabilities": {} }));
    let nothing = Headers { version: Said::Nothing, method: Said::Nothing, name: Said::Nothing };
    let (discover, list) = (offering_tasks("server/discover", &json!({})), offering_tasks("tools/list", &json!({})));
    let list_before = body("tools/list", &json!({}));
    let servers = [
        (Served::Browser, "browser", browser::INSTRUCTIONS, browser::definitions()),
        (Served::Computer, "computer", computer::INSTRUCTIONS, computer::definitions()),
    ];

    for (served, name, instructions, tools) in servers {
        let discovered = at(served, &asks, &headers("server/discover", None), &discover).await;
        let listed = at(served, &asks, &headers("tools/list", None), &list).await;
        let initialized = at(served, &asks, &nothing, &init).await;
        let listed_before = at(served, &asks, &said(), &list_before).await;

        let discovered = &discovered["result"];
        assert_eq!(discovered["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], name);
        assert_eq!(discovered["capabilities"], json!({ "tools": {} }), "no tasks at {name}");
        assert_eq!(discovered["instructions"], instructions);
        let initialized = &initialized["result"];
        assert_eq!(initialized["serverInfo"]["name"], name);
        assert_eq!(initialized["instructions"], instructions);
        for listed in [&listed["result"]["tools"], &listed_before["result"]["tools"]] {
            assert_eq!(listed, &json!(tools), "{name}'s tools");
        }
    }
}

/// By the rule in `crates/worker/src/tools/definition.rs`: read-only for a tool that changes nothing a page, a site, an
/// app or another chat sees, destructive for one a site or an app may act on, idempotent for one that does nothing
/// more asked again, and open-world for every tool, since each reads or acts on what the hub doesn't control. Each
/// tool is listed by its one name, in order.
#[test]
fn each_tools_hints_follow_from_what_it_does() {
    let hints = |tools: Vec<Value>| -> Vec<(String, Value)> {
        let hints_of =
            |tool: Value| (tool["name"].as_str().unwrap_or_default().to_owned(), tool["annotations"].clone());
        tools.into_iter().map(hints_of).collect()
    };
    let read_only = json!({ "readOnlyHint": true, "openWorldHint": true });
    let changing = |destructive: bool, idempotent: bool| json!({ "readOnlyHint": false, "destructiveHint": destructive, "idempotentHint": idempotent, "openWorldHint": true });
    let named = |tools: Vec<(&str, Value)>| -> Vec<(String, Value)> {
        tools.into_iter().map(|(name, hints)| (name.to_owned(), hints)).collect()
    };

    let browsers = hints(browser::definitions());
    let listed: Vec<&str> = browsers.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(listed, BrowserToolName::ALL.map(BrowserToolName::name), "each by the name the hub knows it by");
    assert_eq!(
        browsers,
        named(vec![
            (browser::NAVIGATE, changing(false, true)),
            (browser::NAVIGATE_BACK, changing(false, false)),
            (browser::SNAPSHOT, read_only.clone()),
            (browser::EVALUATE, changing(true, false)),
            (browser::TAKE_SCREENSHOT, read_only.clone()),
            (browser::TABS, changing(false, true)),
            (browser::CLICK, changing(true, false)),
            (browser::TYPE, changing(true, false)),
            (browser::FILL_FORM, changing(true, false)),
            (browser::PRESS_KEY, changing(true, false)),
            (browser::SCROLL, changing(false, false)),
            (browser::HANDLE_DIALOG, changing(true, false)),
        ])
    );
    assert_eq!(
        hints(computer::definitions()),
        named(vec![
            ("open_app", changing(false, false)),
            ("list_windows", read_only.clone()),
            ("read_window", read_only.clone()),
            ("click", changing(true, false)),
            ("type", changing(true, false)),
            ("press_key", changing(true, false)),
            ("set_value", changing(true, false)),
            ("scroll", changing(false, false)),
            ("choose_menu_item", changing(true, false)),
            ("take_screenshot", read_only),
        ])
    );
}
