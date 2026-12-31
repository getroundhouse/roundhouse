//! A chat another chat's agent directs names that chat by its chip, in each prompt the agent wrote and in the queue.

#![cfg(test)]

use gpui_kit::{ElementId, SharedString, TestAppContext};
use protocol::model::{ChatId, Title};
use spec_screens::directed_chats;
use test_hub::{TestHub, Turn};

use crate::support::{Ui, open_on_the_chat};

/// The chat the other directs, in `ledger`, and the directing chat, at work in `harbour`.
fn directed(events: impl FnOnce(&ChatId) -> Vec<protocol::event::EventBody>) -> (TestHub, ChatId, ChatId) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let (ledger, harbour) = (hub.workspace(&project, "ledger"), hub.workspace(&project, "harbour"));
    let directing = hub.chat(&harbour, Turn::Working, directed_chats::directing());
    let chat = hub.chat(&ledger, Turn::Idle, events(&directing));
    (hub, directing, chat)
}

#[gpui_kit::test]
fn the_sender_chip_and_close_confirmation_use_the_current_title_even_before_the_tab_arrives(cx: &mut TestAppContext) {
    let (hub, directing, chat) = directed(directed_chats::directed);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the prompts from the other chat", |ui| !ui.labelled("From Move the parsers").is_empty());

    hub.set_title(&directing, Title::typed("Split the parsers").ok());

    ui.wait("each to name the chat as it's called now", |ui| {
        !ui.labelled("From Split the parsers").is_empty() && ui.labelled("From Move the parsers").is_empty()
    });

    let asked = hub.asked();
    let tabs = hub.wire().hold_seven_requests("Chats.list");
    let sender = ui.shown("sender/").remove(0);
    ui.click(sender);
    ui.wait("the sending chat", |ui| ui.transcript().is_some() && ui.active_chat() == directing);
    assert!(tabs.held() == 1 && !ui.open_chats().contains(&directing), "its tab hasn't arrived");

    let ask = |ui: &mut Ui<'_>| {
        ui.press("secondary-w");
        ui.wait("the question", |ui| ui.asked().is_some_and(|(title, _)| title == "Close “Split the parsers”?"));
    };
    for cancel in ["enter", "escape"] {
        ask(&mut ui);
        ui.press(cancel);
        ui.wait("the question to go", |ui| ui.asked().is_none());
        assert_eq!(asked.last_input::<(ChatId, bool)>("Chats.close"), Some((directing.clone(), false)), "{cancel}");
    }

    ask(&mut ui);
    ui.click("close-chat-act");
    ui.wait("the hub to be told to close it anyway", |_| {
        asked.last_input::<(ChatId, bool)>("Chats.close") == Some((directing.clone(), true))
    });
}

#[gpui_kit::test]
fn a_prompt_another_chats_agent_queued_can_be_sent_removed_or_changed(cx: &mut TestAppContext) {
    let (hub, directing, chat) = directed(|_| Vec::new());
    let queued = directed_chats::queued(&directing);
    let id = |name: &str| ElementId::Name(format!("{name}-{}", queued.client_msg_id).into());
    hub.set_queue(&chat, vec![queued.clone()], true);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the queue", |ui| ui.has(id("queued")));
    let sender = SharedString::from(format!("queued-link/{}", queued.client_msg_id));
    ui.wait("the sending chat's chip", |ui| ui.has(sender.clone()));

    ui.hover(id("queued"));

    assert!(ui.visible(id("remove-queued")) && ui.visible(id("send-queued")), "removed or sent, as any queued prompt");
    ui.click(id("edit-queued"));
    ui.wait("the queue editor", |ui| ui.visible("save-queued-edit"));
    ui.press("secondary-a");
    ui.paste_text("Check the fixture too");
    ui.press("enter");
    assert!(ui.wait_for_queued_text("Check the fixture too").from.is_person());
    assert!(!ui.has(sender));
}

#[gpui_kit::test]
fn a_workspace_start_follows_progress_and_opens_the_workspace(cx: &mut TestAppContext) {
    use protocol::model::WorkspaceStatus;
    let hub = TestHub::new();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let (caller, target) = test_hub::starts::starting(&hub, &source);
    hub.update_workspace(&target, |w| {
        w.status = WorkspaceStatus::Creating;
        w.title = None;
    });
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    let link = "follow-workspace/parser";
    let stop = "follow-stop/parser";
    let progress = |ui: &mut Ui<'_>, stage: &str| {
        ui.shows_label("follow-text/parser", &format!("Following the start of lisbon, {stage}"))
    };
    ui.wait("creation", |ui| progress(ui, "creating workspace") && ui.has(stop));
    assert!(ui.shown("started-workspace/").is_empty() && !ui.has(link));
    assert!(ui.shown("open-workspace/").is_empty());
    hub.update_workspace(&target, |w| w.status = WorkspaceStatus::Ready);
    ui.wait("setup", |ui| progress(ui, "setting up") && ui.has(link) && ui.shown("started-workspace/").len() == 1);
    assert!(ui.shown("open-workspace/").is_empty());
    test_hub::starts::setup_succeeded(&hub, &target);
    ui.wait("the chat to start", |ui| progress(ui, "starting chat"));
    let chat = hub.chat(&target, Turn::Idle, vec![]);
    ui.wait("delivery", |ui| progress(ui, "sending prompt"));
    ui.click(link);
    ui.wait("the new workspace", |ui| ui.transcript().is_some() && ui.active_chat() == chat);
}

#[gpui_kit::test]
fn workspace_start_news_follows_a_rename_and_opens_the_receiving_chat_even_after_another_was_used(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::new();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let (_, receiver) = test_hub::starts::delivered(&hub, &source);
    let target = hub.meta(&receiver).workspace_id;
    hub.chat(&target, Turn::Idle, vec![]);
    let mut ui = Ui::open_on(cx, &hub);
    ui.click(SharedString::from(format!("workspace-{source}")));
    let link = "news-subject/prompt/follow:parser:1";
    ui.wait("the receiving chat", |ui| ui.has(link));
    hub.set_title(&receiver, Title::tidied("Accept empty arrays"));
    ui.wait("the new title", |ui| {
        !ui.labelled("Prompt sent Accept empty arrays ·\u{a0}setup failed (exit 1)").is_empty()
    });
    ui.click(link);
    ui.wait("the receiving chat to open", |ui| ui.transcript().is_some() && ui.active_chat() == receiver);
}

#[gpui_kit::test]
fn a_workspace_start_with_no_record_is_an_ordinary_tool_call(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let caller = test_hub::starts::not_made(&hub, &source);
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    ui.wait("the failed creation", |ui| !ui.labelled("Couldn’t create lisbon: The branch already exists.").is_empty());
    assert!(ui.shown("open-workspace/").is_empty());
    assert!(ui.shown("started-workspace/").is_empty());
}

#[gpui_kit::test]
fn a_workspace_start_whose_chat_was_closed_can_reopen_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let (caller, receiver) = test_hub::starts::closed(&hub, &source);
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    let link = "news-subject/prompt/follow:parser:1";
    ui.wait("the closed chat’s chip", |ui| ui.has(link));
    ui.click(link);
    ui.wait("the reopened chat", |ui| ui.transcript().is_some() && ui.active_chat() == receiver);
    assert!(hub.meta(&receiver).is_open());
    assert_eq!(ui.open_chats(), [receiver], "no extra empty chat");
}

#[gpui_kit::test]
fn stopping_a_workspace_start_follow_leaves_setup_running(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let (caller, workspace) = test_hub::starts::starting(&hub, &source);
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    let stop = "follow-stop/parser";
    ui.wait("the follow", |ui| ui.has(stop));
    ui.click(stop);
    ui.wait("the follow to end", |ui| !ui.has(stop));
    assert!(hub.background(&caller).follows.is_empty());
    assert_eq!(hub.workspace_record(&workspace).setup, protocol::model::SetupStatus::Running);
}

#[gpui_kit::test]
fn the_started_line_expands_the_call_and_its_chip_opens_the_workspace(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let (caller, workspace) = test_hub::starts::starting(&hub, &source);
    hub.update_workspace(&workspace, |w| w.title = None);
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    let label = "Started lisbon";
    ui.wait("the matching call", |ui| !ui.labelled(label).is_empty());
    ui.click_labelled(label, 0);
    ui.wait("the input and output", |ui| ui.labelled(label).iter().any(|line| line.expanded() == Some(true)));
    assert_eq!(ui.active_chat(), caller);
    let open = ui.shown("started-workspace/").remove(0);
    ui.click(open);
    ui.wait("the workspace", |ui| ui.transcript().is_some() && ui.active_chat() == chat);
}

#[gpui_kit::test]
fn a_started_chat_tracks_its_title_and_its_chip_selects_it_in_this_workspace(cx: &mut TestAppContext) {
    let hub = test_hub::starts::with_reviewer();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let (caller, receiver) = test_hub::starts::reviewing(&hub, &source);
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    ui.wait("the started chat", |ui| !ui.labelled("Started Review the parsers").is_empty());
    hub.set_title(&receiver, Title::tidied("Review empty arrays"));
    ui.wait("the new title", |ui| !ui.labelled("Started Review empty arrays").is_empty());
    let open = ui.shown("started-chat/").remove(0);
    ui.click(open);
    ui.wait("the receiving chat", |ui| ui.transcript().is_some() && ui.active_chat() == receiver);
}

#[gpui_kit::test]
fn a_message_tracks_the_receiving_chats_title_and_opens_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let (caller, receiver) = test_hub::starts::messaging(&hub, &source);
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    ui.wait("the message", |ui| !ui.labelled("Message Fix the JSON parser").is_empty());
    hub.set_title(&receiver, Title::tidied("Fix empty arrays"));
    ui.wait("the new title", |ui| !ui.labelled("Message Fix empty arrays").is_empty());
    let open = ui.shown("message-chat/").remove(0);
    ui.click(open);
    ui.wait("the receiving chat", |ui| ui.transcript().is_some() && ui.active_chat() == receiver);
}

#[gpui_kit::test]
fn stopping_a_chat_follow_leaves_the_other_agent_running_and_the_call_still_opens_its_chat(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let (caller, receiver) = test_hub::starts::following_chat(&hub, &source);
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    let stop = "follow-stop/parser";
    ui.wait("the chat follow", |ui| ui.has(stop));
    ui.click(stop);
    ui.wait("the follow to end", |ui| !ui.has(stop));
    assert!(hub.background(&caller).follows.is_empty());
    assert_eq!(hub.controls(&receiver).activity.status, protocol::client::chat_controls::ChatStatus::Working);
    let open = ui.shown("followed-chat/").remove(0);
    ui.click(open);
    ui.wait("the followed chat", |ui| ui.transcript().is_some() && ui.active_chat() == receiver);
}

#[gpui_kit::test]
fn the_question_and_stop_both_open_the_chat_after_the_follow_is_gone(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let (caller, receiver) = test_hub::starts::stopped_following_chat(&hub, &source);
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    ui.wait("the stop and the question", |ui| {
        !ui.shown("unfollowed-chat/").is_empty() && !ui.shown("news-subject/").is_empty()
    });
    let open = ui.shown("news-subject/").remove(0);
    ui.click(open);
    ui.wait("the chat asking", |ui| ui.transcript().is_some() && ui.active_chat() == receiver);
}

#[gpui_kit::test]
fn a_changed_chat_still_opens_by_its_new_title(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let (caller, receiver) = test_hub::starts::changing_chats(&hub, &source);
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    ui.wait("the change", |ui| !ui.labelled("Changed Review the parsers").is_empty());
    hub.set_title(&receiver, Title::tidied("Review empty arrays"));
    ui.wait("the new title", |ui| !ui.labelled("Changed Review empty arrays").is_empty());
    let open = ui.shown("changed-chat/").remove(0);
    ui.click(open);
    ui.wait("the changed chat", |ui| ui.transcript().is_some() && ui.active_chat() == receiver);
}

#[gpui_kit::test]
fn restoring_a_workspace_offers_open_and_archiving_doesnt(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let (caller, workspace) = test_hub::starts::changing_workspaces(&hub, &source);
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    let receiver = hub.chat(&workspace, Turn::Idle, vec![]);
    ui.wait("the archive", |ui| !ui.labelled("Archived Move the JSON parser").is_empty());
    assert!(ui.shown("open-archived-workspace/").is_empty());
    let open = ui.shown("restored-workspace/").remove(0);
    ui.click(open);
    ui.wait("the restored workspace", |ui| ui.transcript().is_some() && ui.active_chat() == receiver);
}

#[gpui_kit::test]
fn the_chat_that_answered_opens_the_other_chats_proposal(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let (caller, _) = test_hub::answers::answering(&hub, &workspace);
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    ui.wait("the answer", |ui| !ui.shown("open-answered-proposal/").is_empty());
    let open = ui.shown("open-answered-proposal/").remove(0);
    ui.click(open);
    ui.wait("the proposal with the answer", |ui| ui.has("proposal-answer"));
}

#[gpui_kit::test]
fn a_proposal_answer_tracks_the_answering_chat_and_opens_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let (asked, source) = test_hub::answers::answered(&hub, &workspace);
    let mut ui = open_on_the_chat(cx, &hub, &asked);
    ui.wait("who answered", |ui| !ui.shown("proposal-by/").is_empty());
    hub.set_title(&source, Title::tidied("Search planning"));
    ui.wait("the current name", |ui| {
        !ui.labelled("Search planning answered Search: A · On the hub · with a note").is_empty()
    });
    let chip = ui.shown("proposal-by/").remove(0);
    ui.click(chip);
    ui.wait("the source chat", |ui| ui.active_chat() == source);
}

#[gpui_kit::test]
fn a_stopped_turn_links_both_chats_and_keeps_the_stopping_chats_name_current(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let source = hub.workspace(&hub.project("signals"), "ledger");
    let (caller, by) = test_hub::starts::stopped_turn(&hub, &source);
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    ui.wait("the two chats", |ui| !ui.labelled("Review the parser changes stopped Fix the JSON parser").is_empty());
    assert_eq!(ui.shown("news-subject/").len(), 1);
    hub.set_title(&by, Title::tidied("Parser review"));
    ui.wait("the renamed chat", |ui| !ui.labelled("Parser review stopped Fix the JSON parser").is_empty());
    let link = ui.shown("news-stopped-by/").remove(0);
    ui.click(link);
    ui.wait("the chat that stopped the turn", |ui| ui.active_chat() == by);
}
