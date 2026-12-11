//! The browser's tools on a real hub and worker, with a stand-in for Chrome as the hub's one build, and a listing of
//! builds nobody serves, so the hub never reads Google's.

use std::path::{Path, PathBuf};

use protocol::attachment::MediaType;
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::McpContent;
use protocol::event::{ContentBlock, EventBody};
use protocol::model::{AttachmentId, HubSettingsChange, Seq, SessionId};

use crate::support::{TestDaemon, calls, is_alive, wait_until};

const SCREENSHOT: &str = "mcp:browser/take_screenshot {}";
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Puts the stand-in where the hub keeps its builds, and returns where it writes what it was asked.
fn with_a_stand_in(daemon: &TestDaemon) -> PathBuf {
    let program = hub::BrowserBuilds::stand_in_at(&daemon.paths().browser_dir).expect("a build for this machine");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    let stand_in = Path::new(env!("CARGO_BIN_FILE_CHROME_STANDIN_chrome_standin"));
    process::testing::install_program(stand_in, &program).unwrap();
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
fn last_given(daemon: &TestDaemon) -> Vec<String> {
    let told: serde_json::Value =
        serde_json::from_slice(&std::fs::read(daemon.agent_state().join("last-mcp-config")).unwrap()).unwrap();
    let mut given: Vec<_> = told["mcpServers"].as_object().unwrap().keys().cloned().collect();
    // Sorted, since a hub of a build with other features can write them in another order.
    given.sort();
    given
}

/// The images a result holds.
type Shown = Vec<(AttachmentId, MediaType)>;

/// What a result says: its summary, then its other texts, kept apart as the agent was given them.
type Said = (Option<String>, Vec<String>);

/// Each tool's result in the chat, in turn: what it says, and its images.
fn results(daemon: &TestDaemon, chat: &SessionId) -> Vec<(Said, Shown)> {
    let (events, _) = daemon.client().session_read(chat, Seq::new(1), 1000, true).unwrap();
    let blocks = events.into_iter().filter_map(|event| match event.body {
        EventBody::AgentUser { blocks, .. } => Some(blocks),
        _ => None,
    });
    let results = blocks.flatten().filter_map(|block| match block {
        ContentBlock::CallResult { output, images, .. } => Some((texts(&output), images)),
        _ => None,
    });
    results
        .map(|(texts, images)| (texts, images.iter().map(|image| (image.id.clone(), image.media_type)).collect()))
        .collect()
}

fn texts(output: &CallOutput) -> Said {
    let CallOutput::Mcp { content, summary, .. } = output else {
        return (None, vec![format!("not an MCP tool's: {output:?}")]);
    };
    let text = |content: &McpContent| match content {
        McpContent::Text { text } => Some(text.clone()),
        _ => None,
    };
    (summary.clone(), content.iter().filter_map(text).collect())
}

/// A running agent keeps the servers it was launched with, so one launched while the browser was on still calls once
/// it's off, and is told why it can't. Each result says what the call did apart from the rest, which is what a chat
/// shows as the call's line.
#[test]
fn an_agent_launched_while_the_browser_is_on_gets_a_screenshot_as_an_image_and_once_its_off_is_told_why_not() {
    let daemon = TestDaemon::start();
    let record = with_a_stand_in(&daemon);
    let client = daemon.client();
    client.hub_configure(browser(true)).unwrap();
    let (_, chat) = daemon.workspace(&client);

    let shot = calls::run(&client, &chat.id, SCREENSHOT, 1);
    let given_while_on = last_given(&daemon);
    let started = browsers(&record);
    client.hub_configure(browser(false)).unwrap();
    let refused = calls::run(&client, &chat.id, SCREENSHOT, 2);

    assert_eq!(given_while_on, ["browser", "roundhouse"]);
    let [(_, false)] = shot.as_slice() else { panic!("one call that worked: {shot:?}") };
    let [(said, shown), (said_off, _)] = results(&daemon, &chat.id).try_into().unwrap_or_else(|all| panic!("{all:?}"));
    let shot_said = "The chat's tab as it shows now: \"about:blank\" at about:blank.";
    assert_eq!(said, (Some("Took a screenshot".to_string()), vec![shot_said.to_string()]));
    let [(image, MediaType::Png)] = shown.as_slice() else { panic!("one PNG: {shown:?}") };
    assert!(client.attachment_read(&chat.id, image).unwrap().starts_with(PNG_SIGNATURE));
    let [(_, true)] = refused.as_slice() else { panic!("one call that failed: {refused:?}") };
    let off = "the hub's browser is off, until a person turns it on in Roundhouse's Settings.";
    let off_said = vec![format!("Couldn't take a screenshot: {off}")];
    assert_eq!(said_off, (Some("Couldn't take a screenshot".to_string()), off_said));
    let [browser] = started.as_slice() else { panic!("one browser: {started:?}") };
    wait_until("the browser to stop once it's off", || !is_alive(*browser));
}
