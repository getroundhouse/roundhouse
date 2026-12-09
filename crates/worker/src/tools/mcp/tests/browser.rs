//! The `browser` server, which passes each call to the hub as an ask, and the hub's answer to the agent as the tool's
//! result.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use protocol::attachment::MediaType;
use protocol::client::{ApiError, ErrorCode};
use protocol::worker::{
    AskReply, BrowserAnswer, BrowserElement, BrowserTabId, BrowserTool, BrowserToolName, FormField, PageImage,
    PageImageBytes, ScrollDirection, UseBrowser, WorkerAsk,
};
use serde_json::{Value, json};

use super::legacy::{body, said};
use super::support::{answered, answered_at, asks, caller, code, headers, hub_answers, offering_tasks, request};
use super::*;
use crate::tools::browser;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n and the rest";

async fn at_browser(asks: &Asks, headers: &Headers, body: &[u8]) -> Answer {
    answered_at(Served::Browser, asks, &caller(), headers, body).await
}

fn names(listed: &Value) -> Vec<&str> {
    let tools = listed["tools"].as_array().map_or_default(Vec::as_slice);
    tools.iter().map(|tool| tool["name"].as_str().unwrap_or_default()).collect()
}

/// It has no tasks, so it says it has none, even to a client that offers them.
#[tokio::test]
async fn the_browser_is_a_separate_server_in_both_versions_with_only_the_browsers_tools_and_no_tasks() {
    let (asks, _) = asks();
    let init =
        body("initialize", &json!({ "protocolVersion": crate::tools::mcp::legacy::VERSION, "capabilities": {} }));
    let nothing = Headers { version: Said::Nothing, method: Said::Nothing, name: Said::Nothing };

    let discovered =
        at_browser(&asks, &headers("server/discover", None), &offering_tasks("server/discover", &json!({}))).await;
    let listed = at_browser(&asks, &headers("tools/list", None), &offering_tasks("tools/list", &json!({}))).await;
    let initialized = at_browser(&asks, &nothing, &init).await;
    let listed_before = at_browser(&asks, &said(), &body("tools/list", &json!({}))).await;

    let discovered = &discovered.to_json()["result"];
    assert_eq!(discovered["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "browser");
    assert_eq!(discovered["capabilities"], json!({ "tools": {} }), "no tasks");
    assert_eq!(discovered["instructions"], browser::INSTRUCTIONS);
    let initialized = &initialized.to_json()["result"];
    assert_eq!(initialized["serverInfo"]["name"], "browser");
    assert_eq!(initialized["instructions"], browser::INSTRUCTIONS);
    for listed in [&listed.to_json()["result"], &listed_before.to_json()["result"]] {
        assert_eq!(names(listed), BrowserToolName::ALL.map(BrowserToolName::name), "each by its one name, in order");
        assert_eq!(listed["tools"], json!(browser::definitions()));
    }
}

/// The summary goes first, as a separate text, so a client finds it there, then the text, then the image, as each
/// version gives one, in base64 with its media type.
#[tokio::test]
async fn a_screenshot_is_asked_of_the_hub_and_its_answer_is_the_result_with_the_summary_first_in_both_versions() {
    let (asks, mut sent) = asks();
    let call = json!({ "name": browser::TAKE_SCREENSHOT, "arguments": {} });
    let image = PageImage { media_type: MediaType::Png, data: PageImageBytes::new(PNG.to_vec()) };
    let summary = Some("Took a screenshot of example.com".to_string());
    let shown = BrowserAnswer { text: "The chat's tab.".into(), image: Some(image), failed: false, summary };
    let content = json!([
        { "type": "text", "text": "Took a screenshot of example.com" },
        { "type": "text", "text": "The chat's tab." },
        { "type": "image", "data": STANDARD.encode(PNG), "mimeType": "image/png" },
    ]);

    let (current, legacy) = (headers("tools/call", Some(browser::TAKE_SCREENSHOT)), said());
    let (calling, calling_before) = (request("tools/call", &call), body("tools/call", &call));

    let calling = at_browser(&asks, &current, &calling);
    let hub = hub_answers(&asks, &mut sent, Ok(AskReply::Browser(shown.clone())));
    let (answer, asked) = tokio::join!(calling, hub);
    let calling_before = at_browser(&asks, &legacy, &calling_before);
    let hub = hub_answers(&asks, &mut sent, Ok(AskReply::Browser(shown)));
    let (answer_before, asked_before) = tokio::join!(calling_before, hub);

    let screenshot = WorkerAsk::Browser(UseBrowser { tool: BrowserTool::TakeScreenshot, key: None });
    assert_eq!((asked, asked_before), (screenshot.clone(), screenshot));
    assert_eq!(answer.to_json()["result"], json!({ "resultType": "complete", "content": content, "isError": false }));
    assert_eq!(answer_before.to_json()["result"], json!({ "content": content, "isError": false }));
}

/// A tool that couldn't do what it's for, as while the hub's browser is off, a hub that couldn't be asked, or one with
/// no browser that refuses the ask, is the agent's to read as the result, not MCP failing. A summary comes first where
/// the hub sent one, as an older hub doesn't.
#[tokio::test]
async fn what_the_hub_couldnt_do_and_a_hub_that_couldnt_answer_are_results_saying_why() {
    let (asks, mut sent) = asks();
    let switch = json!({ "name": browser::TABS, "arguments": { "switch": "T-2" } });
    let off = BrowserAnswer::failed("The hub's browser is off.");
    let refused = BrowserAnswer { summary: Some("Couldn't switch tabs".to_string()), ..off.clone() };
    let unreachable = ApiError::new(ErrorCode::Unavailable, "the worker lost its hub");
    let without_a_browser = ApiError::unsupported_request("this hub", "0.1.0", None);

    let (said_twice, switching) = (headers("tools/call", Some(browser::TABS)), request("tools/call", &switch));

    let calling = at_browser(&asks, &said_twice, &switching);
    let hub = hub_answers(&asks, &mut sent, Ok(AskReply::Browser(refused)));
    let (failed, asked) = tokio::join!(calling, hub);
    let calling = at_browser(&asks, &said_twice, &switching);
    let hub = hub_answers(&asks, &mut sent, Ok(AskReply::Browser(off)));
    let (from_an_older_hub, _) = tokio::join!(calling, hub);
    let calling = at_browser(&asks, &said_twice, &switching);
    let hub = hub_answers(&asks, &mut sent, Err(unreachable));
    let (unanswered, _) = tokio::join!(calling, hub);
    let calling = at_browser(&asks, &said_twice, &switching);
    let hub = hub_answers(&asks, &mut sent, Err(without_a_browser));
    let (unsupported, _) = tokio::join!(calling, hub);

    let WorkerAsk::Browser(UseBrowser { tool, key }) = asked else { panic!("{asked:?}") };
    assert_eq!(tool, BrowserTool::Tabs { switch: Some(BrowserTabId::new("T-2")) });
    assert!(key.is_some(), "a switch changes which tab the chat acts on, so it's keyed");
    let content = |text: &str| json!([{ "type": "text", "text": text }]);
    let failed = &failed.to_json()["result"];
    let summed_up = json!([
        { "type": "text", "text": "Couldn't switch tabs" },
        { "type": "text", "text": "The hub's browser is off." },
    ]);
    assert_eq!((&failed["content"], &failed["isError"]), (&summed_up, &json!(true)));
    let older = &from_an_older_hub.to_json()["result"];
    assert_eq!(older["content"], content("The hub's browser is off."), "with no summary, only the text");
    let unanswered = &unanswered.to_json()["result"];
    let why = "Roundhouse couldn't reach the browser: the worker lost its hub";
    assert_eq!((&unanswered["content"], &unanswered["isError"]), (&content(why), &json!(true)));
    let unsupported = &unsupported.to_json()["result"];
    let why = "Roundhouse's hub refused the call: this hub, version 0.1.0, doesn't know that request";
    assert_eq!((&unsupported["content"], &unsupported["isError"]), (&content(why), &json!(true)));
}

/// Each server answers only its own tools, so neither is reached through the other.
#[tokio::test]
async fn each_server_refuses_the_others_tools_and_the_browser_any_task_or_a_tab_that_isnt_one_without_asking_the_hub() {
    let (asks, mut sent) = asks();
    let call = |name: &str, arguments: Value| request("tools/call", &json!({ "name": name, "arguments": arguments }));
    let roundhouses = "get_diff_comments";

    let at_browser_refused = [
        at_browser(&asks, &headers("tools/call", Some(roundhouses)), &call(roundhouses, json!({}))).await,
        at_browser(&asks, &said(), &body("tools/call", &json!({ "name": roundhouses, "arguments": {} }))).await,
    ];
    let switch_to_a_number =
        at_browser(&asks, &headers("tools/call", Some(browser::TABS)), &call(browser::TABS, json!({ "switch": 2 })))
            .await;
    let tasks =
        at_browser(&asks, &headers("tasks/get", Some("w")), &offering_tasks("tasks/get", &json!({ "taskId": "w" })))
            .await;
    let at_roundhouse = answered(
        &asks,
        &headers("tools/call", Some(browser::TAKE_SCREENSHOT)),
        &call(browser::TAKE_SCREENSHOT, json!({})),
    )
    .await;

    for refused in &at_browser_refused {
        assert_eq!(code(refused), Code::InvalidParams);
    }
    let switch_to_a_number = &switch_to_a_number.to_json()["result"];
    assert_eq!(switch_to_a_number["content"][0]["text"], "`switch` is a tab's ID, as they're listed.");
    assert_eq!(switch_to_a_number["isError"], true, "the agent's to read, not MCP failing");
    assert_eq!(code(&tasks), Code::MethodNotFound);
    assert_eq!(code(&at_roundhouse), Code::InvalidParams);
    assert!(sent.try_recv().is_err(), "refused before the hub is asked");
}

/// What the hub was asked for each call, as the worker heard it, with the CLI naming the call.
async fn asked_of_the_hub(calls: Vec<(&str, Value)>) -> Vec<WorkerAsk> {
    let (asks, mut sent) = asks();
    let mut asked = Vec::new();
    for (name, arguments) in calls {
        let (said, body) = (
            headers("tools/call", Some(name)),
            offering_tasks("tools/call", &json!({ "name": name, "arguments": arguments })),
        );
        let calling = at_browser(&asks, &said, &body);
        let hub = hub_answers(&asks, &mut sent, Ok(AskReply::Browser(BrowserAnswer::said("done"))));
        asked.push(tokio::join!(calling, hub).1);
    }
    asked
}

fn keyed(tool: BrowserTool) -> WorkerAsk {
    WorkerAsk::Browser(UseBrowser { tool, key: Some("toolu_1".into()) })
}

/// Each tool's input is read into the ask, and a call that changes something is keyed by the agent's call where its
/// CLI names it, or else by a new one the worker makes, so the hub does it once. One that only reads isn't.
#[tokio::test]
async fn each_tools_input_is_asked_of_the_hub_and_a_call_that_changes_something_is_keyed() {
    let (asks, mut sent) = asks();
    let asked = asked_of_the_hub(vec![
        (browser::NAVIGATE, json!({ "url": "https://example.com/" })),
        (browser::NAVIGATE_BACK, json!({})),
        (browser::SNAPSHOT, json!({ "find": "add to cart" })),
        (browser::SNAPSHOT, json!({})),
        (browser::EVALUATE, json!({ "function": "() => document.title" })),
        (browser::TAKE_SCREENSHOT, json!({})),
    ])
    .await;
    let unnamed = request("tools/call", &json!({ "name": browser::NAVIGATE_BACK, "arguments": {} }));
    let said = headers("tools/call", Some(browser::NAVIGATE_BACK));
    let calling = at_browser(&asks, &said, &unnamed);
    let hub = hub_answers(&asks, &mut sent, Ok(AskReply::Browser(BrowserAnswer::said("done"))));
    let (_, unnamed) = tokio::join!(calling, hub);

    let unkeyed = |tool| WorkerAsk::Browser(UseBrowser { tool, key: None });
    assert_eq!(
        asked,
        [
            keyed(BrowserTool::Navigate { url: "https://example.com/".to_string() }),
            keyed(BrowserTool::NavigateBack),
            unkeyed(BrowserTool::Snapshot { find: Some("add to cart".to_string()) }),
            unkeyed(BrowserTool::Snapshot { find: None }),
            keyed(BrowserTool::Evaluate { function: "() => document.title".to_string() }),
            unkeyed(BrowserTool::TakeScreenshot),
        ]
    );
    let WorkerAsk::Browser(UseBrowser { key: Some(key), .. }) = unnamed else { panic!("{unnamed:?}") };
    assert_ne!(key.as_str(), "toolu_1", "a new key the worker made where the CLI doesn't name the call");
}

/// Every tool that acts is keyed, so a click or a key asked again isn't done twice. An element's number given as text,
/// as a model sometimes gives it, and a box's value given as `true`, are read as meant.
#[tokio::test]
async fn each_acting_tools_input_is_asked_of_the_hub_keyed() {
    let asked = asked_of_the_hub(vec![
        (browser::CLICK, json!({ "element": 12 })),
        (browser::CLICK, json!({ "element": "12" })),
        (browser::TYPE, json!({ "element": 3, "text": "usb c cable", "submit": true })),
        (browser::TYPE, json!({ "element": 3, "text": "" })),
        (browser::FILL_FORM, json!({ "fields": [{ "element": 4, "value": "Ada" }, { "element": 5, "value": true }] })),
        (browser::PRESS_KEY, json!({ "key": "Control+a" })),
        (browser::SCROLL, json!({ "direction": "down" })),
        (browser::HANDLE_DIALOG, json!({ "accept": true, "promptText": "Ada" })),
        (browser::HANDLE_DIALOG, json!({ "accept": false })),
    ])
    .await;

    let field = |element, value: &str| FormField { element: BrowserElement::new(element), value: value.to_string() };
    assert_eq!(
        asked,
        [
            keyed(BrowserTool::Click { element: BrowserElement::new(12) }),
            keyed(BrowserTool::Click { element: BrowserElement::new(12) }),
            keyed(BrowserTool::Type { element: BrowserElement::new(3), text: "usb c cable".to_string(), submit: true }),
            keyed(BrowserTool::Type { element: BrowserElement::new(3), text: String::new(), submit: false }),
            keyed(BrowserTool::FillForm { fields: vec![field(4, "Ada"), field(5, "true")] }),
            keyed(BrowserTool::PressKey { key: "Control+a".to_string() }),
            keyed(BrowserTool::Scroll { direction: ScrollDirection::Down }),
            keyed(BrowserTool::HandleDialog { accept: true, prompt_text: Some("Ada".to_string()) }),
            keyed(BrowserTool::HandleDialog { accept: false, prompt_text: None }),
        ]
    );
}

#[tokio::test]
async fn a_call_missing_what_it_needs_says_so_without_asking_the_hub() {
    let (asks, mut sent) = asks();
    let call = |name: &str, arguments: Value| request("tools/call", &json!({ "name": name, "arguments": arguments }));

    let mut said = Vec::new();
    for (name, arguments) in [
        (browser::NAVIGATE, json!({})),
        (browser::NAVIGATE, json!({ "url": 7 })),
        (browser::EVALUATE, json!({})),
        (browser::SNAPSHOT, json!({ "find": ["cart"] })),
        (browser::CLICK, json!({})),
        (browser::CLICK, json!({ "element": "the button" })),
        (browser::CLICK, json!({ "element": 0 })),
        (browser::TYPE, json!({ "element": 3 })),
        (browser::FILL_FORM, json!({ "fields": [] })),
        (browser::FILL_FORM, json!({ "fields": [{ "element": 4 }] })),
        (browser::PRESS_KEY, json!({})),
        (browser::SCROLL, json!({ "direction": "sideways" })),
        (browser::HANDLE_DIALOG, json!({ "accept": "yes" })),
    ] {
        let result = at_browser(&asks, &headers("tools/call", Some(name)), &call(name, arguments)).await.to_json();
        assert_eq!(result["result"]["isError"], true, "{result}");
        said.push(result["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string());
    }

    assert_eq!(
        said,
        [
            "Give `url`, the `http` or `https` address to open.",
            "`url` is the address to open, as text.",
            "Give `function`, the source to run.",
            "`find` is words, as text.",
            "Give `element`, a number `snapshot` gave.",
            "`element` is a number `snapshot` gave.",
            "`element` is a number `snapshot` gave.",
            "Give `text`, what to type.",
            "Give `fields`, a list of each field's `element` and `value`.",
            "Each field's `value` is text, or `true` or `false`.",
            "Give `key`, the key to press.",
            "Give `direction`: `up`, `down`, `left` or `right`.",
            "Give `accept`, `true` for OK or `false` for Cancel.",
        ]
    );
    assert!(sent.try_recv().is_err(), "refused before the hub is asked");
}

/// By the rule in `crates/worker/src/tools/browser/definition.rs`: read-only for a tool that changes nothing a page, a
/// site or another chat sees, destructive for one a site may act on, idempotent for one that does nothing more asked
/// again, and open-world for every tool, since each reads or acts on pages of the web.
#[test]
fn each_tools_hints_follow_from_what_it_does() {
    let hints: Vec<(String, Value)> = browser::definitions()
        .into_iter()
        .map(|tool| (tool["name"].as_str().unwrap_or_default().to_string(), tool["annotations"].clone()))
        .collect();
    let read_only = json!({ "readOnlyHint": true, "openWorldHint": true });
    let changing = |destructive: bool, idempotent: bool| json!({ "readOnlyHint": false, "destructiveHint": destructive, "idempotentHint": idempotent, "openWorldHint": true });

    assert_eq!(
        hints,
        [
            (browser::NAVIGATE.to_string(), changing(false, true)),
            (browser::NAVIGATE_BACK.to_string(), changing(false, false)),
            (browser::SNAPSHOT.to_string(), read_only.clone()),
            (browser::EVALUATE.to_string(), changing(true, false)),
            (browser::TAKE_SCREENSHOT.to_string(), read_only),
            (browser::TABS.to_string(), changing(false, true)),
            (browser::CLICK.to_string(), changing(true, false)),
            (browser::TYPE.to_string(), changing(true, false)),
            (browser::FILL_FORM.to_string(), changing(true, false)),
            (browser::PRESS_KEY.to_string(), changing(true, false)),
            (browser::SCROLL.to_string(), changing(false, false)),
            (browser::HANDLE_DIALOG.to_string(), changing(true, false)),
        ]
    );
}
