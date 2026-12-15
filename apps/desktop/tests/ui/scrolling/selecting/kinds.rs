//! Each chat is seeded on an in-memory hub, as the hub records the fake agent's scripts.

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Bounds, Pixels, SharedString, TestAppContext, font, point};
use protocol::capability::calls::Call;
use protocol::capability::calls::call::{Fetch, FindInPage, Search, Shows};
use protocol::event::{ContentBlock, EventBody};
use protocol::fixtures::{ApprovalRequest, approval_request, approve_plan, decided, plan as asking_for};
use protocol::model::ToolUseId;
use spec_screens::mcp_output;
use test_hub::events::{self, said, text, typed_call};

use super::super::{turns, wait_for_the_list_to_settle};
use super::made_up::{advice, command, compacted, open_on_chats_of, show, subagent};
use super::{COMMAND_LINE, LAST, PRINTED, bounds, copy, everything, on_the_reply_saying};
use crate::support::Ui;

pub(super) const ADVISOR_LINE: &str = "Ask the advisor";
/// The advice, in words nothing else in the chat says as its own text.
const ADVICE: &str = "Test the points before the timetable changes.";
/// The prompt that starts the subagent doesn't say what it's asked with the stop.
pub(super) const SUBAGENT_LINE: &str = "Look around";
pub(super) const ASKED: &str = "Look around.";
pub(super) const REPORT: &str = "There's a README here.";
/// Its summary says it too.
const KEEP: &str = "the timetables and the sidings";
const PLAN: &str = "Timetables first, then the sidings, then each junction.";
/// The thought, in words nothing else in the chat says.
const THOUGHT: &str = "The junction comes before the sidings, and each lever frame in its turn.\n\n";

enum Opens {
    /// Labelled this.
    Call(&'static str),
    /// The transcript's setting for every thought.
    Thinking,
    Summary,
}

struct Kind {
    name: &'static str,
    /// The text of this kind, then the reply after it, which [`after`] says.
    chat: Vec<EventBody>,
    opens: Opens,
    copied: fn(&Ui<'_>) -> Copied,
}

/// What a copy has while a text is open, with what's around it, and how many times a copy has each of these once it's
/// closed again, for what else in the chat says them.
type Copied = (String, Vec<(String, usize)>);

/// A plan is selected with the rest, once it's approved.
#[gpui_kit::test]
fn each_kind_of_text_is_selected_with_the_rest_and_one_that_opens_only_while_it_s_open(cx: &mut TestAppContext) {
    let kinds = kinds();
    let mut chats = Vec::from_iter(kinds.iter().map(|kind| kind.chat.clone()));
    chats.push(planned());
    let (_fake, mut ui, chats, _) = open_on_chats_of(cx, chats);

    for (kind, chat) in kinds.into_iter().zip(&chats) {
        show(&mut ui, chat);
        let (name, reply) = (kind.name, after(kind.name));
        let (between, closed_has) = (kind.copied)(&ui);
        open_or_close(&mut ui, &kind.opens, true);
        if matches!(kind.opens, Opens::Call(SUBAGENT_LINE)) {
            // The subagent's report comes on a request apart from the chat's events, so it's waited for.
            ui.wait("the subagent's report", |ui| !ui.shown("report/").is_empty());
        }
        let opened = everything_at_the_end(&mut ui, &reply);
        open_or_close(&mut ui, &kind.opens, false);
        let closed = everything_at_the_end(&mut ui, &reply);

        assert!(opened.contains(&between), "opened, {name} is copied, between the rest: {opened:?}");
        for (said, times) in closed_has {
            assert_eq!(closed.matches(&said).count(), times, "closed, {name} isn't copied: {closed:?}");
        }
        assert!(opened.ends_with(&reply) && closed.ends_with(&reply), "with {name} either way, the rest is copied");
    }
    show(&mut ui, chats.last().unwrap());
    let all = everything_at_the_end(&mut ui, LAST);

    // The prompt has the plan's words too, after what asks for it.
    assert!(all.contains(&format!("\n\n{PLAN}\n\n")), "the plan, between what's before and after it: {all:?}");
    assert!(all.ends_with(LAST), "to the last reply");
}

/// Each of these says what a block holds rather than what came back: a call's line, the red line under one that
/// failed, a block's faint label, and what says there's nothing there.
#[gpui_kit::test]
fn a_copy_of_opened_calls_has_only_what_came_back_and_what_was_run(cx: &mut TestAppContext) {
    let (before, answer) = ("Before the calls.", "Only a red aspect means stop.");
    // The red line under the search says `Error`, then the first line of this.
    let wrong = "regex parse error:\n    Stop(";
    let search = Search { pattern: "Stop(".into(), path: None, files: None, shows: Shows::Lines };
    // Its address is the label over its answer.
    let fetch = Fetch { url: "https://signals.example.com/aspects".into(), asking: None };
    let did = vec![
        text("msg-before", before),
        events::command("msg-run", "toolu-run", "true", Some("Set the points")),
        events::printed("toolu-run", ""),
        typed_call("msg-search", "toolu-search", Call::Search(search)),
        events::failed("toolu-search", wrong),
        typed_call("msg-fetch", "toolu-fetch", Call::Fetch(fetch)),
        said("toolu-fetch", answer),
        text("msg-last", LAST),
    ];
    let prompt = "Check the points.";
    let (_fake, mut ui, _, _) = open_on_chats_of(cx, vec![turns(vec![(prompt.to_owned(), did)])]);
    for line in ["Set the points", "Search", "Fetch"] {
        open_or_close(&mut ui, &Opens::Call(line), true);
    }
    let opened = ["no-output/", "error/", "answer/"].map(|part| ui.shown(part).len());
    assert_eq!(opened, [1; 3], "each call is open: {}", ui.texts_shown());

    let copied = everything_at_the_end(&mut ui, LAST);

    assert_eq!(copied, [prompt, before, "true", wrong, answer, LAST].join("\n\n"));
}

fn mcp_chat(mut events: Vec<EventBody>) -> Vec<EventBody> {
    events.extend([text("last", LAST), events::replied(LAST, 3, 0.01)]);
    events
}

#[gpui_kit::test]
fn matching_mcp_output_copies_only_the_view_in_sight(cx: &mut TestAppContext) {
    let (_hub, mut ui, ..) = open_on_chats_of(cx, vec![mcp_chat(mcp_output::workspace())]);
    ui.click(mcp_output::CALL);

    let formatted = everything_at_the_end(&mut ui, LAST);
    assert_eq!(formatted.matches("Fix the station clock").count(), 1);
    assert!(formatted.contains(r#""title": "Fix the station clock""#), "{formatted:?}");

    ui.click_labelled("Show original", 0);
    let original = everything_at_the_end(&mut ui, LAST);
    assert_eq!(original.matches("Fix the station clock").count(), 1);
    assert!(original.contains(r#""title":"Fix the station clock""#), "{original:?}");

    ui.click(mcp_output::CALL);
    ui.click(mcp_output::CALL);
    ui.click_labelled("Show formatted", 0);
    assert_eq!(everything_at_the_end(&mut ui, LAST), formatted);
}

#[gpui_kit::test]
fn different_mcp_output_keeps_the_text_when_folded_and_find_reopens_the_data(cx: &mut TestAppContext) {
    let (_hub, mut ui, ..) = open_on_chats_of(cx, vec![mcp_chat(mcp_output::stations())]);
    ui.click(mcp_output::CALL);
    let both = everything_at_the_end(&mut ui, LAST);
    assert!(both.contains("Showing 2 of 8") && both.contains("North Point"), "{both:?}");

    ui.click_labelled("Structured data", 0);
    let text = everything_at_the_end(&mut ui, LAST);
    assert!(text.contains("Showing 2 of 8") && !text.contains("North Point"), "{text:?}");

    ui.click(mcp_output::CALL);
    crate::finding::find(&mut ui, "North Point");
    ui.wait("the matching structured data", |ui| ui.visible("structured/event/3/0"));
    crate::finding::settle_with_the_match_in_view(&mut ui);
}

#[gpui_kit::test]
fn dragging_over_a_url_in_a_tool_s_input_copies_just_the_url(cx: &mut TestAppContext) {
    let url = "https://signals.example.com/aspects";
    let find = FindInPage { url: url.into(), pattern: "stop".into() };
    let did = vec![typed_call("msg-find", "find", Call::FindInPage(find)), said("find", "One match.")];
    let (_hub, mut ui, ..) = open_on_chats_of(cx, vec![turns(vec![("Find stop.".to_owned(), did)])]);
    ui.click_labelled("Find in a page", 0);
    settled_at_its_last_row(&mut ui);
    let input = ui.shown("input/").remove(0);
    let input = bounds(&mut ui, input);
    // The URL is on the middle line of the five lines of JSON.
    let prefix = "  \"url\": \"";
    let line = ui
        .cx
        .update_window(ui.handle, |_, window, cx| {
            let text = format!("{prefix}{url}\",");
            let mut run = window.text_style().to_run(text.len());
            run.font = font(look::Type::Code.family(cx));
            window.text_system().shape_line(text.into(), look::Type::Code.size(window), &[run], None)
        })
        .unwrap();
    let at = |byte| point(input.left() + look::Space::Medium.size() + line.x_for_index(byte), input.center().y);

    ui.drag(at(prefix.len()), at(prefix.len() + url.len()));

    assert_eq!(copy(&mut ui), url);
}

fn kinds() -> [Kind; 6] {
    [
        Kind {
            name: "advice",
            chat: asked(&format!("advise:{ADVICE}"), "advice", advice(1, ADVICE)),
            opens: Opens::Call(ADVISOR_LINE),
            // The prompt says it too, before what follows it there.
            copied: |_| (format!("\n\n{ADVICE}\n\n{}", after("advice")), vec![(ADVICE.to_owned(), 1)]),
        },
        Kind {
            name: "a subagent's ask and report",
            chat: asked(
                &format!("agent-calls:1:{SUBAGENT_LINE}"),
                "a subagent's ask and report",
                subagent(1, SUBAGENT_LINE, ASKED, REPORT),
            ),
            opens: Opens::Call(SUBAGENT_LINE),
            copied: |_| {
                let reply = after("a subagent's ask and report");
                let after_its_prompt = format!("{SUBAGENT_LINE}; say:{reply}\n\n{ASKED}\n\n{REPORT}\n\n{reply}");
                (after_its_prompt, vec![(ASKED.to_owned(), 0), (REPORT.to_owned(), 0)])
            },
        },
        Kind {
            name: "a command and its output",
            chat: asked(
                &format!("tool:echo {PRINTED}"),
                "a command and its output",
                command(1, &format!("echo {PRINTED}"), &format!("{PRINTED}\n")),
            ),
            opens: Opens::Call(COMMAND_LINE),
            copied: |_| {
                let between = format!("\n\necho {PRINTED}\n\n{PRINTED}\n\n{}", after("a command and its output"));
                (between, vec![(PRINTED.to_owned(), 1)])
            },
        },
        tool_input_and_output(),
        Kind {
            name: "a thought",
            chat: asked("ponder:1:7", "a thought", vec![events::thought("msg-thought", THOUGHT)]),
            opens: Opens::Thinking,
            copied: |ui| {
                let start: String = thought(ui).chars().take(40).collect();
                (start.clone(), vec![(start, 0)])
            },
        },
        Kind {
            name: "a summary",
            chat: turns(vec![
                (
                    format!("/compact {KEEP}"),
                    vec![compacted(&format!("1. What was asked: the prompts so far.\n2. What to keep: {KEEP}"))],
                ),
                (format!("say:{}", after("a summary")), vec![text("msg-after", &after("a summary"))]),
            ]),
            opens: Opens::Summary,
            // The prompt that asked for the compaction says it too.
            copied: |_| (format!("What to keep: {KEEP}"), vec![(KEEP.to_owned(), 1)]),
        },
    ]
}

fn tool_input_and_output() -> Kind {
    let call = events::mcp("msg-1", "toolu-1", "signals", "check_route", serde_json::json!({ "route": "Siding" }));
    let did = vec![call, events::mcp_said("toolu-1", "Clear.", false)];
    Kind {
        name: "a tool's input and output",
        chat: asked("Check the route.", "a tool's input and output", did),
        opens: Opens::Call("Check route"),
        copied: |_| {
            ("\n\n{\n  \"route\": \"Siding\"\n}\n\nClear.\n\n".into(), vec![("Siding".into(), 0), ("Clear.".into(), 0)])
        },
    }
}

fn asked(script: &str, name: &str, mut did: Vec<EventBody>) -> Vec<EventBody> {
    let reply = after(name);
    did.push(text("msg-after", &reply));
    turns(vec![(format!("{script}; say:{reply}"), did)])
}

fn planned() -> Vec<EventBody> {
    let (call, approval) = ("toolu-plan", "approval-plan");
    let request =
        ApprovalRequest { tool_use_id: Some(ToolUseId::from(call)), ..approval_request(approval, asking_for(PLAN)) };
    let approved = decided(approval, approve_plan());
    let planning = vec![
        typed_call("msg-plan", call, Call::Plan),
        request.into(),
        approved,
        said(call, "User has approved your plan."),
    ];
    turns(vec![(format!("plan:{PLAN}"), planning), (format!("say:{LAST}"), vec![text("msg-last", LAST)])])
}

fn open_or_close(ui: &mut Ui<'_>, opens: &Opens, open: bool) {
    match opens {
        Opens::Call(line) => {
            let lines = ui.labelled(line);
            let newest = lines.last().unwrap_or_else(|| panic!("no line labelled {line}"));
            ui.click(newest.path().last().unwrap().clone());
        }
        Opens::Thinking => {
            let transcript = ui.transcript().unwrap();
            ui.cx.update_entity(&transcript, |t, cx| t.set_thinking_open(open, cx));
        }
        Opens::Summary => {
            let compacted =
                ui.events().into_iter().find(|event| matches!(event.body, EventBody::AgentCompacted { .. }));
            ui.click(SharedString::from(format!("compaction/event/{}/0", compacted.unwrap().seq)));
        }
    }
}

fn after(name: &str) -> String {
    format!("After {name}: {LAST}")
}

/// The chat is given the focus by a click on the newest reply, which says `reply`.
fn everything_at_the_end(ui: &mut Ui<'_>, reply: &str) -> String {
    ui.keep_to_the_end();
    let window = settled_at_its_last_row(ui);
    let on_it = on_the_reply_saying(ui, window, reply);
    everything(ui, on_it)
}

/// A subagent's events have places in the log the chat's rows don't, so this goes by the rows.
pub(super) fn settled_at_its_last_row(ui: &mut Ui<'_>) -> Bounds<Pixels> {
    let rows = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.row_count());
    wait_for_the_list_to_settle(ui, rows - 1);
    ui.cx.update_window(ui.handle, |_, window, _| window.find("transcript").bounds()).unwrap()
}

pub(super) fn thought(ui: &Ui<'_>) -> String {
    let thought = ui.events().into_iter().find_map(|event| match event.body {
        EventBody::Assistant { blocks, .. } => blocks.iter().find_map(|block| match block {
            ContentBlock::Thinking { text, .. } => Some(text.clone()),
            _ => None,
        }),
        _ => None,
    });
    thought.unwrap()
}
