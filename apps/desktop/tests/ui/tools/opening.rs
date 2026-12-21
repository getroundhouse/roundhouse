#![cfg(test)]

use std::io::Cursor;
use std::time::Duration;

use gpui_kit::test::ElementSnapshot;
use gpui_kit::{AppContext as _, ElementId, Pixels, TestAppContext, px};
use image::ImageFormat;
use protocol::attachment::{Attachment, AttachmentBytes, MediaType, NewAttachment};
use protocol::capability::calls::call::{Fetch, Read, WebSearch};
use protocol::capability::calls::output::WebResult;
use protocol::capability::calls::{Call, CallOutput};
use protocol::event::{ContentBlock, EventBody};
use protocol::model::{AttachmentId, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{
    self, advice_failed, advised, advised_encrypted, failed, finished_turn, first_turn, text, typed_call, typed_result,
    user_prompt,
};

use crate::support::{Ui, scripted_workspace};

/// The fake agent's commands come with no description.
pub(crate) const COMMAND_LINE: &str = "Run";
/// The advisor's call, which the API runs rather than the agent.
const ADVISOR_LINE: &str = "Ask the advisor";

#[gpui_kit::test]
fn opening_a_background_command_shows_both_the_launch_and_the_later_failure(cx: &mut TestAppContext) {
    use protocol::capability::calls::output::Ended;
    use protocol::event::{TaskChange, TaskOutcome};

    let output = protocol::fixtures::command_output("Started", None, Ended::Backgrounded { task: "job".into() });
    let did = vec![
        events::command("m", "c", "check", None),
        typed_result("c", output, false),
        EventBody::TaskChanged {
            task: "job".into(),
            call: None,
            change: TaskChange::Ended,
            outcome: Some(TaskOutcome::Failed),
        },
    ];
    let (_hub, mut ui) = open_on_a_turn(cx, did);
    assert_eq!(command_open(&mut ui, 0), Some(false));
    ui.click_labelled(COMMAND_LINE, 0);
    ui.wait("the command's details", |ui| !ui.shown("background/").is_empty());
    assert_eq!(ui.shown("output/").len(), 1);
    assert_eq!(ui.labelled("Run, Failed").len(), 1);
}

#[gpui_kit::test]
fn a_call_opens_to_what_it_did_and_closes_again(cx: &mut TestAppContext) {
    // The hub records nothing for what `true` printed, where the CLI sends a sentence saying it printed nothing.
    let (_fake, mut ui) =
        open_on_a_turn(cx, [ran(1, "echo printed-by-the-tool", "printed-by-the-tool\n"), ran(2, "true", "")].concat());
    assert_eq!(command_open(&mut ui, 0), Some(false), "a call starts closed");
    assert!(ui.shown("output/").is_empty());

    ui.click_labelled(COMMAND_LINE, 0);

    assert_eq!(command_open(&mut ui, 0), Some(true));
    assert_eq!(ui.shown("command/").len(), 1, "the command");
    assert_eq!(ui.shown("output/").len(), 1, "and what it printed");

    ui.click_labelled(COMMAND_LINE, 0);

    assert_eq!(command_open(&mut ui, 0), Some(false));
    assert!(ui.shown("output/").is_empty());

    ui.click_labelled(COMMAND_LINE, 1);

    assert_eq!(command_open(&mut ui, 1), Some(true), "the command that printed nothing opens");
    assert!(ui.shown("output/").is_empty(), "it printed nothing to show");
    assert_eq!(ui.shown("no-output/").len(), 1, "so it says so");
}

/// A read of an image opens to the image the hub kept, as a window test of an image a tool sent back reaching the
/// window from where the hub keeps it.
#[gpui_kit::test]
fn a_read_of_an_image_opens_to_the_image_the_hub_kept_which_opens_over_the_window(cx: &mut TestAppContext) {
    let (_hub, mut ui) = after_reading_an_image(cx);
    assert!(ui.shown("picture/").is_empty(), "a call starts closed");

    ui.click_labelled("Read 1 image", 0);

    ui.wait("the image, from the hub", |ui| ui.shown("picture/").len() == 1);
    assert!(!ui.has_dialog(), "nothing is over the window until it's clicked");

    let sent_back = ui.shown("picture/").remove(0);
    ui.click(sent_back);

    assert!(ui.has_dialog() && ui.shown("opened-picture").len() == 1, "it opens over the window");
    ui.press("escape");
    assert!(!ui.has_dialog(), "and Escape closes it");
}

#[gpui_kit::test]
fn the_image_chip_opens_the_file_as_it_is_now_and_keeps_the_recorded_image_folded(cx: &mut TestAppContext) {
    let (hub, mut ui) = after_reading_an_image(cx);
    let current = protocol::model::FileContents::Image {
        media_type: MediaType::Png,
        data: AttachmentBytes::new(crate::attachments::png()),
        version: None,
    };
    hub.set_worktree_file("shot.png", current);
    let chip = ui.shown("call-file/").remove(0);
    ui.click(chip);
    ui.wait("the current 4 by 3 image in the file tab", |ui| {
        ui.has("show-file-tab")
            && ui
                .cx
                .read_entity(&crate::all_files::viewer(ui), desktop::file_view::FileView::shown_image)
                .is_some_and(|description| description.starts_with("PNG · 4 × 3 ·"))
    });
    ui.press("secondary-w");
    ui.wait("the call", |ui| !ui.labelled("Read 1 image").is_empty());
    assert_eq!(ui.labelled("Read 1 image")[0].expanded(), Some(false));
    assert!(ui.shown("picture/").is_empty());
}

fn after_reading_an_image(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let (hub, mut ui) = scripted_workspace(cx);
    // A click lets go a pixel from where it pressed, and the frame takes a click only inside its edge.
    let mut png = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(40, 30, image::Rgba([200, 30, 30, 255])).write_to(&mut png, ImageFormat::Png).unwrap();
    let bytes = png.into_inner();
    hub.queue_turn(move |mut turn| {
        let bytes = bytes.clone();
        async move {
            let call = turn.next_id("toolu");
            let attachment = Attachment {
                id: AttachmentId::from(turn.next_id("img")),
                name: "shot.png".into(),
                media_type: MediaType::Png,
                size_bytes: u64::try_from(bytes.len()).unwrap(),
            };
            turn.event(typed_call(
                &turn.next_id("msg"),
                &call,
                Call::Read(Read { path: "shot.png".into(), lines: None, pages: None }),
            ));
            let result = EventBody::AgentUser {
                subagent: None,
                blocks: vec![ContentBlock::CallResult {
                    tool_use_id: call.into(),
                    output: CallOutput::Image { image: attachment.clone(), prompt: None },
                    is_error: false,
                    denied: None,
                    images: Vec::new(),
                }],
            };
            turn.event_with_attachments(result, vec![NewAttachment { attachment, data: AttachmentBytes::new(bytes) }]);
            turn.say("done");
        }
    });
    ui.paste_text("read:shot.png; say:done");
    ui.press("enter");
    ui.wait_idle_with("the turn to finish", |text| text.contains("done"));
    (hub, ui)
}

/// Entries in the reply before the call, so the transcript can scroll further up past the call than any walk here
/// takes it, with room for a narrower font.
const BEFORE: usize = 300;
/// Entries in the reply after it, so what the call shows stays in the window as a walk scrolls the transcript up.
const AFTER: usize = 100;

fn words(count: usize) -> String {
    Vec::from_fn(count, |n| format!("Entry {}.", n + 1)).join(" ")
}

/// Gives the IDs of the block's command and of its output.
pub(super) fn open_on_a_command<'a>(
    cx: &'a mut TestAppContext,
    command: &str,
    printed: &str,
) -> (TestHub, Ui<'a>, ElementId, ElementId) {
    let (hub, mut ui) = open_on_a_call(cx, ran(1, command, printed), COMMAND_LINE);
    assert_eq!(command_open(&mut ui, 0), Some(true));
    let (command, output) = (ui.shown("command/").remove(0), ui.shown("output/").remove(0));
    (hub, ui, command, output)
}

/// The call is open, with the transcript at its end.
pub(super) fn open_on_a_call<'a>(cx: &'a mut TestAppContext, did: Vec<EventBody>, line: &str) -> (TestHub, Ui<'a>) {
    let (hub, mut ui) = open_on_words_around(cx, did);
    to_the_end(&mut ui);
    ui.click_labelled(line, 0);
    (hub, ui)
}

pub(super) fn open_on_words_around(cx: &mut TestAppContext, did: Vec<EventBody>) -> (TestHub, Ui<'_>) {
    let mut events = vec![text("msg-before", &words(BEFORE))];
    events.extend(did);
    events.extend([text("msg-after", &words(AFTER)), text("msg-done", "done")]);
    let (hub, mut ui) = open_on_a_turn(cx, events);
    // Once every row there is measured, so what's above is as tall as it's drawn.
    ui.settle(Duration::from_millis(16));
    let above = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| {
        let (list, top) = (t.list(), t.list().top());
        (0..top.row).map(|row| list.row_height(row).unwrap_or_default()).sum::<Pixels>() + top.offset
    });
    assert!(above > px(400.0), "the transcript can scroll a long way up past the window's top: {above:?}");
    (hub, ui)
}

pub(super) fn open_on_a_turn(cx: &mut TestAppContext, did: Vec<EventBody>) -> (TestHub, Ui<'_>) {
    let mut events = first_turn(user_prompt("Check the signals."), []);
    events.extend(did);
    events.push(finished_turn(12, 0.04));
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, SessionStatus::Idle, events);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the turn's end", |ui| ui.events().iter().any(|e| matches!(e.body, EventBody::TurnEnded { .. })));
    (hub, ui)
}

/// A command's call and what it printed, as the hub records them from Claude.
pub(super) fn ran(n: usize, command: &str, printed: &str) -> Vec<EventBody> {
    let call = format!("toolu-{n}");
    vec![events::command(&format!("msg-{n}"), &call, command, None), events::printed(&call, printed)]
}

fn command_open(ui: &mut Ui<'_>, n: usize) -> Option<bool> {
    ui.labelled(COMMAND_LINE).get(n).and_then(ElementSnapshot::expanded)
}

#[gpui_kit::test]
fn a_call_to_the_advisor_opens_to_its_advice_or_a_line_saying_why_there_is_none(cx: &mut TestAppContext) {
    let advisor = |id: &str| typed_call(&format!("msg-{id}"), id, Call::Advisor);
    let (_fake, mut ui) = open_on_a_turn(
        cx,
        vec![
            advisor("srvtoolu-1"),
            advised_encrypted("msg-srvtoolu-1", "srvtoolu-1"),
            advisor("srvtoolu-2"),
            advised("msg-srvtoolu-2", "srvtoolu-2", "Test it first."),
            advisor("srvtoolu-3"),
            advice_failed("msg-srvtoolu-3", "srvtoolu-3", "overloaded"),
            advisor("srvtoolu-4"),
            EventBody::ToolCallDropped { tool_use_id: "srvtoolu-4".into() },
            advisor("srvtoolu-5"),
            advised("msg-srvtoolu-5", "srvtoolu-5", ""),
            // Last, so the turn ends on it, and nothing went on without it.
            text("msg-before-the-last", "One more thing to ask."),
            advisor("srvtoolu-6"),
        ],
    );
    assert_eq!(ui.labelled(ADVISOR_LINE).len(), 6, "a line for each call, the failed one too");
    let parts = ["encrypted/", "advice/", "dropped/", "empty-reply/", "no-reply/"];
    let shown = |ui: &mut Ui<'_>| parts.map(|part| ui.shown(part).len());
    assert_eq!(shown(&mut ui), [0; 5], "a call starts closed");

    // The chat is taken to its end each time, since a call opens under its line, which a click keeps still.
    let cases = [
        (Some("encrypted/"), "a reply only the agent can read"),
        (Some("advice/"), "a reply that can be read"),
        (None, "a call that failed, whose line says so, and opens to nothing more"),
        (Some("dropped/"), "a call the agent went on without, rather than one whose reply might still come"),
        (Some("empty-reply/"), "a reply with nothing in it"),
        (Some("no-reply/"), "a call the turn ended on, with no reply at all"),
    ];
    for (at, (part, case)) in cases.into_iter().enumerate() {
        ui.click_labelled(ADVISOR_LINE, at);
        to_the_end(&mut ui);

        assert_eq!(shown(&mut ui), parts.map(|shows| usize::from(Some(shows) == part)), "{case}, of {parts:?}");
        ui.click_labelled(ADVISOR_LINE, at);
    }
}

#[gpui_kit::test]
fn a_web_search_without_details_stays_still_and_shows_no_empty_frame(cx: &mut TestAppContext) {
    let search = |id: &str, query: &str| {
        typed_call(
            &format!("msg-{id}"),
            id,
            Call::WebSearch(WebSearch { query: query.into(), only_domains: Vec::new(), not_domains: Vec::new() }),
        )
    };
    let page =
        WebResult { title: "Cargo workspaces".into(), url: "https://doc.rust-lang.org/cargo".into(), snippet: None };
    let (_fake, mut ui) = open_on_a_turn(
        cx,
        vec![
            search("ws-1", "omitted query"),
            typed_result("ws-1", CallOutput::Words { text: String::new() }, false),
            search("ws-2", "zero matches"),
            typed_result("ws-2", CallOutput::WebResults { results: Vec::new(), summary: None }, false),
            search("ws-3", "with pages"),
            typed_result(
                "ws-3",
                CallOutput::WebResults { results: vec![page], summary: Some("Summary.".into()) },
                false,
            ),
            search("ws-4", "prose only"),
            typed_result("ws-4", CallOutput::Words { text: "Found in words.".into() }, false),
            search("ws-5", "failed query"),
            failed("ws-5", "Search backend returned HTTP 503."),
        ],
    );
    ui.click_label("Search the web, 4 calls");
    let unavailable = ui.labelled("Search the web, Results not available");
    assert_eq!(unavailable.len(), 1);
    assert_eq!(unavailable[0].expanded(), None, "unavailable search is still, not expandable");
    let nothing = ui.labelled("Search the web, Nothing found");
    assert_eq!(nothing.len(), 1);
    assert_eq!(nothing[0].expanded(), None, "zero-match search is still, not expandable");

    let expandable: Vec<Option<bool>> = ui.labelled("Search the web").into_iter().map(|el| el.expanded()).collect();
    assert_eq!(
        expandable,
        [Some(false), Some(false), Some(false)],
        "searches with pages, prose, or error details remain expandable"
    );

    ui.click_labelled("Search the web", 0);
    assert_eq!(ui.labelled("Search the web")[0].expanded(), Some(true));
    assert_eq!(ui.labelled("Cargo workspaces").len(), 1, "opened search renders its page link");
    assert_eq!(ui.shown("summary/").len(), 1);
    ui.click_labelled("Search the web", 0);

    ui.click_labelled("Search the web", 1);
    assert!(ui.labelled("Cargo workspaces").is_empty());
    assert_eq!(ui.shown("summary/").len(), 1);
    ui.click_labelled("Search the web", 1);

    ui.click_labelled("Search the web", 2);
    assert_eq!(ui.shown("error/").len(), 1, "failed search still opens to its full error output");
}

#[gpui_kit::test]
fn a_click_on_a_page_a_web_search_found_opens_it_in_the_browser(cx: &mut TestAppContext) {
    let search = WebSearch { query: "cargo workspaces".into(), only_domains: Vec::new(), not_domains: Vec::new() };
    let page =
        WebResult { title: "Cargo workspaces".into(), url: "https://doc.rust-lang.org/cargo".into(), snippet: None };
    let found = CallOutput::WebResults { results: vec![page], summary: None };
    let did = vec![typed_call("msg-ws-1", "ws-1", Call::WebSearch(search)), typed_result("ws-1", found, false)];
    let (_fake, mut ui) = open_on_a_turn(cx, did);
    ui.click_labelled("Search the web", 0);

    ui.click_labelled("Cargo workspaces", 0);

    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://doc.rust-lang.org/cargo"));
}

#[gpui_kit::test]
fn a_tool_with_no_drawing_opens_to_what_the_agent_sent_then_what_came_back(cx: &mut TestAppContext) {
    let call = events::mcp("msg-1", "toolu-1", "github", "create_issue", serde_json::json!({ "title": "A bug" }));
    let (_fake, mut ui) = open_on_a_turn(cx, vec![call, events::mcp_said("toolu-1", "Created #12", false)]);
    let parts = |ui: &mut Ui<'_>| [ui.shown("input/").len(), ui.shown("output/").len()];
    assert_eq!(parts(&mut ui), [0, 0], "a call starts closed");

    ui.click_labelled("Create issue", 0);

    assert_eq!(parts(&mut ui), [1, 1], "what the agent sent, then what came back");
}

pub(super) fn to_the_end(ui: &mut Ui<'_>) {
    ui.cx.update_entity(&ui.transcript().unwrap(), |t, cx| {
        t.list().go_to_latest();
        cx.notify();
    });
}

#[gpui_kit::test]
fn a_filename_opens_the_current_file_at_the_line_read_and_leaves_the_call_shut(cx: &mut TestAppContext) {
    let path = "notes #1%20.txt";
    let read = events::read_lines("read", "tool-1", path, 113, 1);
    let (hub, mut ui) = open_on_a_turn(cx, vec![read, events::read_back("tool-1", 113, "Old")]);
    let now = "Current\n".repeat(200);
    hub.set_worktree_file(path, protocol::model::FileContents::Text { text: now.clone(), version: None });
    ui.wait("the filename", |ui| !ui.shown("call-file/").is_empty());
    let chip = ui.shown("call-file/").remove(0);
    ui.click(chip);

    ui.wait("the current file", |ui| crate::all_files::shown_text(ui).as_deref() == Some(&now) && ui.has("file-lines"));
    ui.wait("line 113", |ui| {
        ui.cx.read_entity(&crate::file_lines::lines(ui), |lines, cx| {
            lines.in_view(cx).is_some_and(|rows| rows.contains(&112))
        })
    });
    ui.press("secondary-w");
    ui.wait("the call still closed", |ui| ui.labelled("Read 1 line").iter().any(|row| row.expanded() == Some(false)));
}

#[gpui_kit::test]
fn a_site_opens_the_page_fetched_and_leaves_the_call_shut(cx: &mut TestAppContext) {
    let url = "https://example.org/guide";
    let fetch = Call::Fetch(Fetch { url: url.into(), asking: None });
    let (_hub, mut ui) = open_on_a_turn(cx, vec![typed_call("fetch", "tool-1", fetch)]);
    ui.wait("the site", |ui| !ui.shown("call-site/").is_empty());
    let chip = ui.shown("call-site/").remove(0);
    ui.click(chip);
    assert_eq!(ui.cx.opened_url().as_deref(), Some(url));
    assert_eq!(ui.labelled("Fetch")[0].expanded(), Some(false));
}
