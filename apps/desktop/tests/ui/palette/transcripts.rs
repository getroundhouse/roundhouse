use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::event::EventBody;
use protocol::model::{RevisionNumber, Seq, SessionStatus, WorkspaceStatus};
use test_hub::TestHub;
use test_hub::events::{text, turn, user_prompt};

use super::made_up::{sidebar_exchange, two_matching_chats};
use crate::support::{Ui, archive_elsewhere, open_on_the_chat_six as open_on_the_chat, with_a_chat};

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
    let mut ui = Ui::open_on_six(cx, &hub);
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
    assert_eq!(hub.asked().count("transcript_search"), 1);
    assert_eq!(hub.asked().last("transcript_preview").unwrap()["mode"], "allow_typos");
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
    ui.click(row);
    ui.wait("the other workspace’s preview", |ui| ui.has("go-to-message"));
    assert_eq!(ui.active_chat(), current);
    ui.click("next-match");
    ui.wait("the older match", |ui| ui.has("go-to-message"));
    ui.cx.update_window(ui.handle, |_, window, cx| window.double_click(row, cx)).unwrap();

    ui.wait("the older prompt in the other chat", |ui| {
        ui.transcript()
            .is_some_and(|t| ui.cx.read_entity(&t, |t, _| t.session_id() == &other && t.found_row() == Some(1)))
    });
    assert!(!ui.has_dialog());
    assert_eq!(hub.asked().count("transcript_preview"), 3);
}

#[gpui_kit::test]
fn a_double_click_waits_for_its_preview_unless_the_selection_changes(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let mut events = Vec::new();
    turn(&mut events, user_prompt("keep this row"), [text("a", "Sure")]);
    let old = hub.workspace(&project, "oak");
    hub.chat(&old, SessionStatus::Idle, events.clone());
    archive_elsewhere(&hub, &old);
    let current = hub.chat(&hub.workspace(&project, "maple"), SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &current);
    ui.press("secondary-shift-k");
    ui.input("keep this row");
    ui.wait("the active workspace’s preview", |ui| ui.has("go-to-message"));
    let held = hub.wire().hold(|r| matches!(r, protocol::client::ClientRequest::TranscriptPreview(_)));
    let double_click_archived = |ui: &mut Ui| {
        ui.cx.update_window(ui.handle, |_, window, cx| window.double_click(("palette-choice", 1_usize), cx)).unwrap();
        ui.wait("the archived preview request", |_| held.held() == 1);
    };

    double_click_archived(&mut ui);
    ui.click(("palette-choice", 0_usize));
    held.let_go();
    ui.wait("the active preview again", |ui| ui.has("go-to-message"));
    assert_eq!(ui.active_chat(), current);

    held.hold();
    double_click_archived(&mut ui);
    ui.press("escape");
    held.let_go();
    crate::catching_up::throughout(&mut ui, "the late preview leaves the chat alone", |ui| {
        !ui.has_dialog() && ui.active_chat() == current
    });

    ui.wait_out_the_dialog_going();
    ui.press("secondary-shift-k");
    ui.input("keep this row");
    ui.wait("the active preview", |ui| ui.has("go-to-message"));
    held.hold();
    double_click_archived(&mut ui);
    held.let_go();
    ui.wait("the read-only view", |ui| ui.has("restore-workspace"));
    assert_eq!(ui.view().selected(), Some(&old));
}

#[gpui_kit::test]
fn previewing_a_closed_chat_does_not_reopen_it_until_enter(cx: &mut TestAppContext) {
    use protocol::fixtures::events::{replied, turn_ending_with};
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "oak");
    let mut events = Vec::new();
    let answer = "Keep this row in place.";
    turn_ending_with(&mut events, user_prompt("What should happen?"), [text("a", answer)], replied(answer, 1, 0.01));
    turn(&mut events, user_prompt("Count."), (0..700).map(|i| text(&format!("m{i}"), "count")));
    turn(&mut events, user_prompt("An unrelated request."), [text("aside", "Keep this row in view.")]);
    let closed = hub.chat(&workspace, SessionStatus::Idle, events);
    hub.close(&closed, 4);
    let open = hub.chat(&workspace, SessionStatus::Idle, vec![]);
    let mut ui = open_on_the_chat(cx, &hub, &open);
    ui.press("secondary-shift-k");
    ui.input("keep this row");
    ui.wait("the final answer", |ui| ui.has("go-to-message"));
    assert!(!hub.session(&closed).unwrap().is_open());
    assert_eq!(ui.active_chat(), open);
    let loading = closed.clone();
    let held =
        hub.wire().hold(move |r| matches!(r, protocol::client::ClientRequest::SessionReadPlaces(p) if p.id == loading));
    ui.press("enter");
    ui.wait("the opened chat to start loading", |ui| ui.active_chat() == closed && held.held() > 0);
    held.let_go();
    ui.wait("the rendered reply in the reopened chat", |ui| {
        ui.active_chat() == closed
            && ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.found_row() == Some(2) && t.event_at(2).is_some())
    });
    crate::finding::settle_with_the_match_in_view(&mut ui);
    assert_eq!(hub.asked().count("session_find"), 0);
    assert!(!ui.has("find-bar"));
    ui.press("secondary-f");
    assert!(ui.has("find-bar"));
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
    assert_eq!(hub.asked().count("session_find"), 0);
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
            t.drawn_event_at(5).is_some_and(|event| event.seq == taken.seq)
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
    hub.connect("test").unwrap().workspace_archive(&archived, false).unwrap();
    let mut ui = Ui::open_on_six(cx, &hub);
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
    let search = hub.asked().last("transcript_search").unwrap();
    assert_eq!(search["scope"]["project_id"], signals.as_str());
    assert_eq!(search["scope"]["archive"], "only");
    assert_eq!(hub.asked().last("transcript_preview").unwrap()["workspace"], archived.as_str());
    ui.press("escape");
    assert!(ui.shows_label("palette-project", "signals"));
    assert!(ui.shows_label("palette-archive", "Only archived"));
    ui.press("enter");
    ui.wait("the archived workspace", |ui| ui.has("restore-workspace"));
    assert_eq!(ui.view().selected(), Some(&archived));
    assert_eq!(ui.view().records().workspace(&archived).unwrap().status, WorkspaceStatus::Archived);
    ui.click("restore-workspace");
    ui.wait("the restored workspace", |ui| {
        ui.view().selected() == Some(&archived) && ui.pane().is_some() && ui.view().busy.is_free()
    });
    assert!(!ui.has("restore-workspace"));
}

#[gpui_kit::test]
fn while_a_search_waits_only_the_latest_typing_gets_another_lookup_and_preview(cx: &mut TestAppContext) {
    use protocol::client::ClientRequest;
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "oak");
    let mut events = Vec::new();
    turn(&mut events, user_prompt("sidebar"), [text("a", "Okay")]);
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    let held = hub.wire().hold(|request| matches!(request, ClientRequest::TranscriptSearch(_)));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.press("secondary-k");
    ui.input("s");
    assert_eq!(hub.asked().count("transcript_search"), 0);
    ui.press("secondary-enter");
    ui.wait("the held lookup", |_| held.held() == 1);
    ui.input("idebar");
    held.let_go();
    ui.wait("the latest preview", |ui| ui.has("go-to-message"));
    assert_eq!(hub.asked().count("transcript_search"), 2);
    assert_eq!(hub.asked().count("transcript_preview"), 1);
    assert_eq!(hub.asked().last("transcript_preview").unwrap()["query"], "sidebar");
}

#[gpui_kit::test]
fn changing_archive_filter_gets_one_new_result_list_and_uses_its_spelling_in_the_preview(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    for name in ["oak", "maple", "elm"] {
        let workspace = hub.workspace(&project, name);
        let mut events = Vec::new();
        turn(&mut events, user_prompt("sidebar"), [text("a", "Okay")]);
        hub.chat(&workspace, SessionStatus::Idle, events);
        if name == "elm" {
            archive_elsewhere(&hub, &workspace);
        }
    }
    let mut ui = Ui::open_on_six(cx, &hub);
    ui.wait("an active workspace", |ui| ui.pane().is_some());
    ui.press("secondary-shift-k");
    let held = hub.wire().hold(|r| matches!(r, protocol::client::ClientRequest::TranscriptSearch(_)));
    ui.input("sidebar");
    ui.wait("the pending search", |_| held.held() == 1);
    ui.press("down");
    held.let_go();
    ui.wait("the preview across all three workspaces", |ui| ui.has("go-to-message"));
    assert_eq!(hub.asked().last("transcript_preview").unwrap()["mode"], "as_typed");
    ui.click(("palette-choice", 1_usize));
    ui.wait("the second active workspace", |ui| {
        hub.asked().count("transcript_preview") == 2 && ui.has("go-to-message")
    });
    let selected = hub.asked().last("transcript_preview").unwrap();
    ui.click("palette-archive");
    ui.click_menu_item("Hiding archived");
    ui.wait("the active workspaces' preview", |ui| {
        hub.asked().count("transcript_preview") >= 3 && ui.has("go-to-message")
    });
    assert_eq!(hub.asked().count("transcript_search"), 2);
    let filtered = hub.asked().last("transcript_preview").unwrap();
    assert_eq!(filtered["mode"], "allow_typos");
    assert_eq!(filtered["workspace"], selected["workspace"]);
    ui.click("palette-archive");
    ui.click_menu_item("Only archived");
    ui.wait("the sole archived workspace", |ui| {
        hub.asked().count("transcript_preview") >= 4 && ui.has("go-to-message")
    });
    assert_ne!(hub.asked().last("transcript_preview").unwrap()["workspace"], selected["workspace"]);
}

#[gpui_kit::test]
fn seven_wraps_to_the_older_prompt_and_jumps_without_either_legacy_request(cx: &mut TestAppContext) {
    use protocol::client::ClientRequest;

    let hub = TestHub::new();
    let (_, other) = two_matching_chats(&hub);
    let held =
        hub.wire().hold(|r| matches!(r, ClientRequest::TranscriptSearch(_) | ClientRequest::TranscriptPreview(_)));
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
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
    assert_eq!(held.held(), 0);
    assert_eq!(hub.asked().count("session_find"), 0);
}
