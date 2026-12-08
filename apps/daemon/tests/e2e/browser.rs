//! The browser's tools on a real hub and worker, with a stand-in for Chrome as the hub's one build, and a listing of
//! builds nobody serves, so the hub never reads Google's.

use std::path::PathBuf;

use protocol::attachment::MediaType;
use protocol::capability::settings::Settings;
use protocol::event::{ContentBlock, EventBody};
use protocol::model::{AgentKind, AttachmentId, HubSettingsChange, Seq, SessionId};

use crate::support::calls;
use crate::support::{Stack, is_alive, wait_until};

const SCREENSHOT: &str = "mcp:browser/take_screenshot {}";
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Puts the stand-in where the hub keeps its builds, and returns where it writes what it was asked.
fn with_a_stand_in(stack: &Stack) -> PathBuf {
    let program = hub::BrowserBuilds::stand_in_at(&stack.paths().browser_dir).expect("a build for this machine");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    let stand_in = process::testing::Example::new("chrome_standin").path();
    process::testing::install_program(&stand_in, &program).unwrap();
    program.with_file_name("standin-record.jsonl")
}

/// The stand-in's processes, each of a start of the browser, after the first, which only asks the build its user agent.
/// A start's line is its first, so a line still being written, which is left out, is never one.
fn browsers(record: &PathBuf) -> Vec<u32> {
    let read = std::fs::read_to_string(record).unwrap_or_default();
    let lines = read.lines().filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok());
    let pids: Vec<_> = lines.filter_map(|line| line["pid"].as_u64()).collect();
    pids.into_iter().skip(1).map(|pid| u32::try_from(pid).unwrap()).collect()
}

fn browser(on: bool) -> HubSettingsChange {
    HubSettingsChange { browser_on: Some(on), ..HubSettingsChange::default() }
}

/// The servers the agent was last launched with, by name.
fn last_given(stack: &Stack) -> Vec<String> {
    let told: serde_json::Value =
        serde_json::from_slice(&std::fs::read(stack.agent_state().join("last-mcp-config")).unwrap()).unwrap();
    let mut given: Vec<_> = told["mcpServers"].as_object().unwrap().keys().cloned().collect();
    // Sorted, since a hub of a build with other features can write them in another order.
    given.sort();
    given
}

/// The images of each tool's result in the chat, in turn.
fn images(stack: &Stack, chat: &SessionId) -> Vec<Vec<(AttachmentId, MediaType)>> {
    let (events, _) = stack.client().session_read(chat, Seq::new(1), 1000, true).unwrap();
    let blocks = events.into_iter().filter_map(|event| match event.body {
        EventBody::AgentUser { blocks, .. } => Some(blocks),
        _ => None,
    });
    let results = blocks.flatten().filter_map(|block| match block {
        ContentBlock::CallResult { images, .. } => Some(images),
        _ => None,
    });
    results.map(|images| images.iter().map(|image| (image.id.clone(), image.media_type)).collect()).collect()
}

/// A running agent keeps the servers it was launched with, so one launched while the browser was on still calls once
/// it's off, and is told why it can't. One launched after isn't given the server.
#[test]
fn an_agent_launched_while_the_browser_is_on_gets_a_screenshot_as_an_image_and_once_its_off_is_told_why_not() {
    let stack = Stack::start();
    let record = with_a_stand_in(&stack);
    let client = stack.client();
    client.hub_configure(browser(true)).unwrap();
    let (workspace, chat) = stack.workspace(&client);

    let shot = calls::run(&client, &chat.id, SCREENSHOT, 1);
    let given_while_on = last_given(&stack);
    let started = browsers(&record);
    client.hub_configure(browser(false)).unwrap();
    let refused = calls::run(&client, &chat.id, SCREENSHOT, 2);
    let after = client.session_create(&workspace.id, AgentKind::Claude, Settings::default(), None).unwrap();
    calls::run(&client, &after.id, "mcp:get_diff_comments {}", 1);
    let given_while_off = last_given(&stack);

    assert_eq!(given_while_on, ["browser", "roundhouse"]);
    let [(text, false)] = shot.as_slice() else { panic!("one call that worked: {shot:?}") };
    assert_eq!(text, "The chat's tab as it shows now: \"about:blank\" at about:blank.");
    let [shown, _] = images(&stack, &chat.id).try_into().unwrap_or_else(|all| panic!("{all:?}"));
    let [(image, MediaType::Png)] = shown.as_slice() else { panic!("one PNG: {shown:?}") };
    assert!(client.attachment_read(&chat.id, image).unwrap().starts_with(PNG_SIGNATURE));
    let [(why, true)] = refused.as_slice() else { panic!("one call that failed: {refused:?}") };
    let off = "the hub's browser is off, until a person turns it on in Roundhouse's Settings.";
    assert_eq!(why, &format!("Couldn't take a screenshot: {off}"));
    assert_eq!(given_while_off, ["roundhouse"]);
    let [browser] = started.as_slice() else { panic!("one browser: {started:?}") };
    wait_until("the browser to stop once it's off", || !is_alive(*browser));
}

/// Chrome opens a file of the hub's machine if it's asked to, so an agent's call for one is refused before Chrome is
/// asked anything, or even started.
#[test]
fn an_agents_call_to_open_a_file_of_the_hubs_machine_is_refused_without_starting_chrome() {
    let stack = Stack::start();
    let record = with_a_stand_in(&stack);
    let client = stack.client();
    client.hub_configure(browser(true)).unwrap();
    let (_, chat) = stack.workspace(&client);

    let refused = calls::run(&client, &chat.id, r#"mcp:browser/navigate {"url":"file:///etc/hosts"}"#, 1);

    let [(why, true)] = refused.as_slice() else { panic!("one call that failed: {refused:?}") };
    assert_eq!(
        why,
        "Didn't open \"file:///etc/hosts\", which is a `file:` address: the browser opens only `http` and `https` \
         addresses."
    );
    assert_eq!(browsers(&record), Vec::<u32>::new(), "Chrome started");
}
