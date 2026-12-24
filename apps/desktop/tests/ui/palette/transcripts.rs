use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::client::log::TranscriptGroup;
use protocol::client::transcripts::{PreviewOutcome, Search, SearchOutcome, Spelling};
use protocol::event::EventBody;
use protocol::find::NeedleError;
use protocol::model::{ArchiveFilter, RevisionNumber, Seq, SessionStatus, WorkspaceId, WorkspaceStatus};
use test_hub::TestHub;
use test_hub::events::{text, turn, user_prompt};

use super::made_up::{sidebar_chat, sidebar_exchange, two_matching_chats};
use crate::support::{Ui, archive_elsewhere, open_on_the_chat, with_a_chat};

fn last_preview(hub: &TestHub) -> (Search, Spelling, WorkspaceId, i64, u64) {
    hub.asked().last_input("Transcripts.preview").unwrap()
}

#[gpui_kit::test]
fn a_closed_chat_in_an_archive_stays_closed_and_archived_after_a_jump(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let old = hub.workspace(&project, "maple");
    let mut events = Vec::new();
    turn(&mut events, user_prompt("keep this row"), [text("a", "Sure")]);
    let chat = hub.chat(&old, SessionStatus::Idle, events);
    hub.close(&chat, 4);
    archive_elsewhere(&hub, &old);
    with_a_chat(&hub, &project, "oak");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the active workspace", |ui| ui.pane().is_some());
    ui.press("secondary-k");
    ui.input("keep this row");
    ui.press("enter");
    ui.wait("a preview", |ui| ui.has("go-to-message"));
    ui.press("escape");
    assert!(ui.has_dialog());
    ui.press("secondary-enter");
    ui.wait("the same preview", |ui| ui.has("go-to-message"));
    ui.press("enter");
    ui.wait("the read-only view", |ui| ui.has("restore-workspace"));
    assert!(ui.pane().is_none());
    assert_eq!(ui.view().selected(), Some(&old));
    assert!(!ui.view().records().session(&chat).unwrap().is_open());
    assert_eq!(ui.view().records().workspace(&old).unwrap().status, WorkspaceStatus::Archived);
    ui.press("secondary-f");
    assert!(ui.has("find-bar"));
}

#[gpui_kit::test]
fn direct_search_steps_to_a_prompt_outside_the_loaded_pages(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "oak");
    let mut events = sidebar_exchange();
    turn(&mut events, user_prompt("Count."), (0..700).map(|i| text(&format!("m{i}"), "count")));
    turn(&mut events, user_prompt("move the sidebar"), [text("b", "Done")]);
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.click("search");
    ui.input("siedbar teh");
    ui.wait("two matches", |ui| ui.has("go-to-message"));
    assert_eq!(hub.asked().count("Transcripts.search"), 1);
    assert_eq!(last_preview(&hub).1, Spelling::AllowTypos);
    ui.press("secondary-g");
    ui.wait("the older preview", |ui| ui.has("go-to-message"));
    ui.click("go-to-message");
    ui.wait("the first prompt", |ui| {
        ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.found_row() == Some(1) && t.event_at(1).is_some())
    });
    crate::finding::settle_with_the_match_in_view(&mut ui);
    ui.press("secondary-g");
    assert!(ui.has("find-bar"), "after the jump, Find Next opens Find in this chat");
    ui.press("escape");
    ui.press("secondary-shift-k");
    assert!(ui.has_dialog());
    ui.press("escape");
    assert!(!ui.has_dialog());
}

#[gpui_kit::test]
fn double_clicking_opens_the_match_selected_in_the_preview(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (current, other) = two_matching_chats(&hub);
    let mut ui = open_on_the_chat(cx, &hub, &current);
    ui.press("secondary-shift-k");
    ui.input("sidebar");
    ui.wait("the first preview", |ui| ui.has("go-to-message"));

    let row = ("palette-choice", 1_usize);
    let held = hub.wire().hold_next_seven_handler("Transcripts.preview");
    ui.click(row);
    ui.wait("the other workspace’s preview request", |_| held.held() == 1);
    let first = last_preview(&hub);
    ui.click("next-match");
    ui.click("next-match");
    assert_eq!(hub.asked().count("Transcripts.preview"), 4);
    assert_eq!(last_preview(&hub), first);
    ui.wait("the same offset again after replacing the held preview", |ui| ui.has("go-to-message"));
    assert_eq!(ui.active_chat(), current);
    ui.click("next-match");
    ui.wait("the older match", |ui| ui.has("go-to-message"));
    ui.cx.update_window(ui.handle, |_, window, cx| window.double_click(row, cx)).unwrap();

    ui.wait("the older prompt in the other chat", |ui| {
        ui.transcript()
            .is_some_and(|t| ui.cx.read_entity(&t, |t, _| t.session_id() == &other && t.found_row() == Some(1)))
    });
    assert!(!ui.has_dialog());
    assert_eq!(hub.asked().count("Transcripts.preview"), 5);
}

#[gpui_kit::test]
fn a_double_click_waits_for_its_preview_unless_the_selection_changes(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let old = hub.workspace(&project, "oak");
    hub.chat(&old, SessionStatus::Idle, sidebar_exchange());
    archive_elsewhere(&hub, &old);
    let current = hub.chat(&hub.workspace(&project, "maple"), SessionStatus::Idle, sidebar_exchange());
    let mut ui = open_on_the_chat(cx, &hub, &current);
    ui.press("secondary-shift-k");
    ui.input("sidebar");
    ui.wait("the active workspace’s preview", |ui| ui.has("go-to-message"));
    let double_click_archived = |ui: &mut Ui| {
        let held = hub.wire().hold_next_seven_handler("Transcripts.preview");
        ui.cx.update_window(ui.handle, |_, window, cx| window.double_click(("palette-choice", 1_usize), cx)).unwrap();
        ui.wait("the archived preview request", |_| held.held() == 1);
        held
    };

    let held = double_click_archived(&mut ui);
    ui.click(("palette-choice", 0_usize));
    ui.wait("the active preview replacing the held archived preview", |ui| ui.has("go-to-message"));
    ui.wait("the archived preview cancelled", |_| held.held() == 0);
    assert_eq!(ui.active_chat(), current);

    let held = double_click_archived(&mut ui);
    ui.press("escape");
    ui.wait("the archived preview cancelled", |_| held.held() == 0);
    assert!(!ui.has_dialog() && ui.active_chat() == current, "the abandoned preview leaves the chat alone");

    ui.wait_out_the_dialog_going();
    ui.press("secondary-shift-k");
    ui.input("sidebar");
    ui.wait("the active preview", |ui| ui.has("go-to-message"));
    double_click_archived(&mut ui).let_go();
    ui.wait("the read-only view", |ui| ui.has("restore-workspace"));
    assert_eq!(ui.view().selected(), Some(&old));
}

#[gpui_kit::test]
fn a_response_drawn_as_an_answer_lands_on_the_answer_even_without_the_words(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "oak");
    let mut events = Vec::new();
    let from = protocol::prompt::PromptFrom::ProposalResponse {
        by: None,
        proposal: "p".into(),
        revision: RevisionNumber::FIRST,
    };
    let prompt = protocol::prompt::Prompt::new("I chose the left sidebar");
    let seq = turn(&mut events, EventBody::UserPrompt { client_msg_id: None, prompt, from }, [text("a", "Okay")]);
    turn(&mut events, user_prompt("Count."), (0..700).map(|i| text(&format!("m{i}"), "count")));
    turn(&mut events, user_prompt("Last step."), [text("aside", "The left sidebar")]);
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.press("secondary-shift-k");
    ui.input("left sidebar");
    ui.wait("the response preview", |ui| ui.has("go-to-message"));
    ui.press("enter");
    ui.wait("the answer in view", |ui| ui.visible(format!("answered-proposal/{seq}")));
    assert_eq!(hub.asked().count("Transcripts.find"), 0);
}

#[gpui_kit::test]
fn a_queued_prompt_moves_from_the_end_to_where_the_agent_took_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "oak");
    let mut events = Vec::new();
    test_hub::events::start_turn(&mut events, user_prompt("Plan it"));
    events.push(user_prompt("use the left sidebar"));
    let chat = hub.chat(&workspace, SessionStatus::Running, events);
    let mut last = hub.events_from(&chat, Seq::default()).pop().unwrap();
    let prompt = last.seq;
    let following = hub.following();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.press("secondary-shift-k");
    ui.input("left sidebar");
    ui.wait("the waiting prompt", |ui| ui.has("go-to-message"));
    ui.press("enter");
    crate::finding::settle_with_the_match_in_view(&mut ui);

    ui.press("secondary-shift-k");
    ui.input("left sidebar");
    ui.wait("the same preview", |ui| ui.has("go-to-message"));
    following.send_after(&mut last, text("b", "Finishing up"));
    following.send_after(&mut last, test_hub::events::finished_turn(3, 0.01));
    let taken = following.send_after(&mut last, EventBody::PromptTaken { prompt });
    ui.wait("the prompt to move", |ui| {
        ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| {
            t.drawn_event_at(5).is_some_and(|event| event.seq == prompt && t.log().through() >= taken.seq)
        })
    });
    assert_eq!(ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.found_row()), Some(5));
    super::jumps::highlighted(&mut ui, prompt);
    ui.press("enter");
    crate::finding::settle_with_the_match_in_view(&mut ui);
    assert_eq!(ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.found_row()), Some(5));
}

#[gpui_kit::test]
fn a_prompt_taken_pages_after_it_was_sent_still_shows_its_text(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "oak");
    let mut events = Vec::new();
    test_hub::events::start_turn(&mut events, user_prompt("Count."));
    events.push(user_prompt("use the left sidebar"));
    events.extend((0..700).map(|i| text(&format!("m{i}"), "count")));
    events.push(test_hub::events::finished_turn(3, 0.01));
    let row = events.len();
    events.push(EventBody::PromptTaken { prompt: Seq::new(3) });
    events.push(text("a", "Done"));
    events.push(test_hub::events::finished_turn(3, 0.01));
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.press("secondary-shift-k");
    ui.input("left sidebar");
    ui.wait("the queued prompt preview", |ui| ui.has("go-to-message"));
    ui.press("enter");
    ui.wait("the prompt where it was taken", |ui| {
        ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.found_row() == Some(row))
    });
    crate::finding::settle_with_the_match_in_view(&mut ui);
}

#[gpui_kit::test]
fn filters_survive_the_round_trip_and_restoring_is_explicit(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let signals = hub.project("signals");
    let archived = hub.workspace(&signals, "maple");
    let elsewhere = hub.workspace(&hub.project("cloud"), "maple");
    let active = hub.workspace(&signals, "maplewood");
    for workspace in [&archived, &elsewhere, &active] {
        let mut events = Vec::new();
        turn(&mut events, user_prompt("maple"), [text("a", "Sure")]);
        hub.chat(workspace, SessionStatus::Idle, events);
    }
    archive_elsewhere(&hub, &elsewhere);
    hub.connector_with_seven()(&"test".into()).unwrap().workspace_archive(&archived, false).unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("an active workspace", |ui| ui.view().selected() == Some(&active) && ui.pane().is_some());
    ui.press("secondary-k");
    ui.input("maple");
    ui.press("tab");
    ui.press("enter");
    ui.click_menu_item("signals");
    ui.click("palette-archive");
    ui.click_menu_item("Only archived");
    ui.press("secondary-enter");
    ui.wait("the archived preview", |ui| ui.has("go-to-message"));
    let (search,): (Search,) = hub.asked().last_input("Transcripts.search").unwrap();
    assert_eq!(search.scope.project_id, Some(signals));
    assert_eq!(search.scope.archive, ArchiveFilter::Only);
    assert_eq!(last_preview(&hub).2, archived);
    ui.press("escape");
    assert!(ui.shows_label("palette-project", "signals"));
    assert!(ui.shows_label("palette-archive", "Only archived"));
    ui.press("enter");
    ui.wait("the archived workspace", |ui| ui.has("restore-workspace"));
    assert_eq!(ui.view().selected(), Some(&archived));
    assert_eq!(ui.view().records().workspace(&archived).unwrap().status, WorkspaceStatus::Archived);
    ui.click("restore-workspace");
    ui.wait("the restored workspace", |ui| {
        ui.view().selected() == Some(&archived) && ui.pane().is_some() && ui.is_free()
    });
    assert!(!ui.has("restore-workspace"));
}

#[gpui_kit::test]
fn transcript_search_explains_call_failures_and_an_invalid_preview(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let chat = sidebar_chat(&hub);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let wire = hub.wire();
    ui.press("secondary-shift-k");
    let says = |ui: &mut Ui<'_>, message: &str| {
        ui.wait(message, |ui| ui.shows_label("transcript-search-status", message));
    };

    wire.omit_next_seven("Transcripts.search");
    ui.input("s");
    says(&mut ui, "Update this hub to search transcripts.");

    wire.disconnect_after_next_seven("Transcripts.search");
    ui.input("i");
    says(&mut ui, "Tried to search transcripts, but the hub didn't respond.");

    wire.respond_seven("Transcripts.preview", PreviewOutcome::Invalid(NeedleError::TooLong));
    ui.input("debar");
    says(&mut ui, "Couldn't search transcripts: that's longer than can be looked for");

    wire.respond_seven(
        "Transcripts.search",
        SearchOutcome::Found {
            mode: Spelling::AsTyped,
            groups: vec![TranscriptGroup { workspace: "oak".into(), count: 0, newest_ms: 0 }],
        },
    );
    ui.input("s");
    says(&mut ui, "Couldn't search transcripts: malformed message");
    assert!(!ui.has("go-to-message"));
}

#[gpui_kit::test]
fn while_a_search_waits_only_the_latest_typing_gets_another_lookup_and_preview(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let chat = sidebar_chat(&hub);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let held = hub.wire().hold_next_seven_handler("Transcripts.search");
    ui.press("secondary-k");
    ui.input("s");
    assert_eq!(hub.asked().count("Transcripts.search"), 0);
    ui.press("secondary-enter");
    ui.wait("the first search held at the handler", |_| held.held() == 1);
    ui.input("idebar");
    assert_eq!(hub.asked().count("Transcripts.search"), 2, "before releasing the held search");
    ui.wait("the latest preview after replacing the search held at the handler", |ui| ui.has("go-to-message"));
    assert_eq!(hub.asked().count("Transcripts.preview"), 1);
    assert_eq!(last_preview(&hub).0.query, "sidebar");
}

#[gpui_kit::test]
fn changing_archive_filter_gets_one_new_result_list_and_uses_its_spelling_in_the_preview(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    for name in ["oak", "maple", "elm"] {
        let workspace = hub.workspace(&project, name);
        hub.chat(&workspace, SessionStatus::Idle, sidebar_exchange());
        if name == "elm" {
            archive_elsewhere(&hub, &workspace);
        }
    }
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("an active workspace", |ui| ui.pane().is_some());
    ui.press("secondary-shift-k");
    let held = hub.wire().hold_next_seven_handler("Transcripts.search");
    ui.input("sidebar");
    ui.wait("the pending search", |_| held.held() == 1);
    ui.press("down");
    held.let_go();
    ui.wait("the preview across all three workspaces", |ui| ui.has("go-to-message"));
    assert_eq!(last_preview(&hub).1, Spelling::AsTyped);
    let held = hub.wire().hold_next_seven_handler("Transcripts.preview");
    ui.click(("palette-choice", 1_usize));
    ui.wait("the second active workspace", |_| held.held() == 1);
    ui.press("enter");
    let selected = last_preview(&hub);
    ui.click("palette-archive");
    ui.click_menu_item("Hiding archived");
    ui.wait("the active workspaces' preview", |ui| {
        hub.asked().count("Transcripts.preview") >= 3 && ui.has("go-to-message")
    });
    assert_eq!(hub.asked().count("Transcripts.search"), 2);
    let filtered = last_preview(&hub);
    assert_eq!(filtered.1, Spelling::AllowTypos);
    assert_eq!(filtered.2, selected.2);
    ui.click("palette-archive");
    ui.click_menu_item("Only archived");
    ui.wait("the sole archived workspace", |ui| {
        hub.asked().count("Transcripts.preview") >= 4 && ui.has("go-to-message")
    });
    assert_ne!(last_preview(&hub).2, selected.2);
}

#[gpui_kit::test]
fn stepping_back_wraps_to_the_older_prompt_and_jumps_to_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (_, other) = two_matching_chats(&hub);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the current chat", |ui| ui.transcript().is_some());
    ui.press("secondary-shift-k");
    ui.input("siedbar teh");
    ui.wait("the first preview", |ui| ui.has("go-to-message"));
    ui.click(("palette-choice", 1_usize));
    ui.wait("the other workspace", |ui| ui.has("go-to-message"));
    ui.press("secondary-shift-g");
    ui.wait("its last match", |ui| ui.has("go-to-message"));
    ui.click("go-to-message");
    ui.wait("the older prompt in the other chat", |ui| {
        ui.transcript()
            .is_some_and(|t| ui.cx.read_entity(&t, |t, _| t.session_id() == &other && t.found_row() == Some(1)))
    });
    assert_eq!(hub.asked().count("Transcripts.find"), 0);
}
