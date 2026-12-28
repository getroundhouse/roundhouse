#![cfg(test)]

use gpui_kit::{BackGesturePhase, TestAppContext};
use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::by_text;
use protocol::capability::calls::Call;
use protocol::client::titles::RenameOutcome;
use protocol::event::EventBody;
use protocol::fixtures::{question, typed_command};
use protocol::model::SessionStatus;
use spec_screens::subagent_chats;
use test_hub::events::{command, edit, printed, said};
use test_hub::{TestHub, ask_about_call, rename_workspace};

use crate::support::{Phone, TestDaemon, a_workspace, id};

#[gpui_kit::test]
fn seven_marks_an_unloaded_prompt_in_the_outline(cx: &mut TestAppContext) {
    use test_hub::events::{first_turn, text, user_prompt};

    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let replies = (0..700).map(|i| text(&format!("reply-{i}"), "more"));
    hub.chat(&workspace.id, SessionStatus::Idle, first_turn(user_prompt("start"), replies));
    let mut phone = Phone::open_on_seven(cx, &hub);

    phone.open_chat(&workspace);
    phone.wait("the tick where the prompt was taken", |phone| phone.has("outline-tick/1"));

    assert!(phone.prompts().is_empty());
}

#[gpui_kit::test]
fn opens_a_listed_workspace_on_the_chat_it_has_and_talks_in_it(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let chat = hub.chat(&workspace.id, SessionStatus::Idle, Vec::new());
    let mut phone = Phone::open_on(cx, &hub);

    phone.open_chat(&workspace);
    phone.send("hello from the phone");

    // The scripted agent echoes the prompt it was given.
    phone.wait("the agent's answer", |phone| phone.assistant_text().contains("echo: hello from the phone"));
    let sessions = hub.sessions(&workspace.id);
    assert_eq!(sessions.iter().map(|s| &s.id).collect::<Vec<_>>(), [&chat], "the phone made no chat");
    assert!(phone.swipe_back(BackGesturePhase::Cancelled), "the chat takes a swipe in from its edge");
    assert!(phone.has("composer"), "and stays when it's let go short");
    assert!(phone.swipe_back(BackGesturePhase::Committed));
    assert!(phone.has("return-to-chat"));
    phone.tap("drawer-back");
    assert!(phone.has("hub"), "the list");
    assert!(!phone.swipe_back(BackGesturePhase::Committed), "which has nothing to go back to");
}

#[gpui_kit::test]
fn a_workspace_link_shows_as_a_chip_and_sends_as_an_address(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    hub.chat(&workspace.id, SessionStatus::Idle, Vec::new());
    let asked = hub.asked();
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let text = format!("See {}", protocol::link::Link::Workspace(workspace.id.clone()));
    phone.type_into("composer", &text);
    assert!(!phone.has(("prompt-link", 4usize)), "the last word is still being typed");
    phone.type_text(" next");
    let text = format!("{text} next");
    assert!(phone.has(("prompt-link", 4usize)));
    assert_eq!(phone.typed(), text);
    phone.tap("send");
    phone.wait("the message with its address", |_| asked.submitted().is_some_and(|prompt| prompt.text == text));
}

#[gpui_kit::test]
fn the_chats_header_names_the_workspace_as_its_record_does(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    assert_eq!(phone.chat_title().as_deref(), Some(workspace.label()));

    let desktop = hub.connector_with_seven()(&"desktop".into()).unwrap();
    let renamed = desktop.send(rename_workspace(&workspace.id, "Renamed on the desktop")).wait();
    assert_eq!(renamed, Ok(RenameOutcome::Renamed));

    phone.wait("the new title", |phone| phone.chat_title().as_deref() == Some("Renamed on the desktop"));
}

#[gpui_kit::test]
fn the_chat_says_the_agent_is_working_until_its_turn_ends(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    assert!(!phone.has("working-line"));

    let done = hub.hold_turn_then_say("Done.");
    phone.send("work");
    phone.wait("the working line", |phone| phone.has("working-line"));

    done.open();
    let chat = phone.chat_shown().unwrap();
    phone.wait("the turn to end", |phone| {
        hub.session(&chat).is_some_and(|chat| chat.status == SessionStatus::Idle) && !phone.has("working-line")
    });
}

#[gpui_kit::test]
fn allows_a_tool_use_in_the_composers_place(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let run = typed_command("echo changed >> a.txt");
    asking(&hub, Call::Command(run.clone()), Asks::Call { call: Call::Command(run) });

    phone.send("change a.txt");
    phone.next_open_approval();
    phone.wait("the request to be asked", |phone| phone.has(id("question-answer-0")));
    assert!(!phone.has("composer"), "asked in the composer's place");
    assert!(hub.decisions_sent(&workspace.id).is_empty(), "not until it's allowed");
    phone.tap(id("question-answer-0"));
    phone.tap(id("question-send"));

    phone.wait("the agent to be told", |_| !hub.decisions_sent(&workspace.id).is_empty());
    assert!(matches!(hub.decisions_sent(&workspace.id)[..], [Decision::Allow { .. }]), "allowed");
    phone.wait("the composer to be back", |phone| phone.has("composer"));
}

#[gpui_kit::test]
fn review_hides_when_a_tall_question_fills_the_phone_and_the_answer_buttons_stay_in_reach(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = protocol::model::ChatQuestion {
        question: question("Which month should the report start with?", &months, false),
        context: Some("The report will cover twelve months, starting with the one you choose.".into()),
    };
    let asked =
        EventBody::QuestionAsked { question_id: "month".into(), questions: vec![month], reply: None, withdrawn: None };
    hub.chat(&workspace.id, SessionStatus::Idle, vec![asked]);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.wait("the bottom of the question and Review", |phone| phone.has("skip") && phone.has("questions"));

    phone.tap("questions");
    assert!(!phone.has("questions"), "the card fills the chat after the jump");
    assert!(phone.bounds("answer").bottom() <= phone.bounds("composer").top());
    phone.tap(("choice", 0usize));
    phone.tap("answer");
    phone.wait("the answer to go through", |phone| !phone.has("questions") && !phone.has("skip"));
    assert_eq!(hub.asked().count("chat_question_answer"), 1);
}

#[gpui_kit::test]
fn answers_a_question_by_typing(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let questions = vec![question("Which day?", &["Monday", "Tuesday"], false)];
    asking(&hub, Call::Questions, Asks::Questions { questions: questions.clone() });
    phone.send("ask me");
    phone.next_open_approval();
    phone.wait("the question", |phone| phone.has(id("question-other")));

    phone.tap(id("question-other"));
    phone.type_text("Friday, if that works");
    phone.tap(id("question-send"));

    phone.wait("the typed answer, sent to the agent", |_| !hub.decisions_sent(&workspace.id).is_empty());
    let [Decision::Answer { answers }] = &hub.decisions_sent(&workspace.id)[..] else { panic!("not an answer") };
    assert_eq!(by_text(&questions, answers)["Which day?"], "Friday, if that works");
}

/// Has the next turn make `call` and ask the person `asks` about it, and finish the call once they've answered.
fn asking(hub: &TestHub, call: Call, asks: Asks) {
    hub.queue_turn(move |mut turn| {
        let (call, asks) = (call.clone(), asks.clone());
        async move {
            if let (id, Some(_)) = ask_about_call(&mut turn, call, asks).await {
                turn.event(said(id.as_str(), "Done."));
            }
        }
    });
}

#[gpui_kit::test]
fn a_chat_carries_on_after_the_hub_restarts(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    let workspace = daemon.workspace();
    let mut phone = Phone::paired(cx, &daemon);
    phone.open_chat(&workspace);

    daemon.stop_hub();
    phone.wait("the connection to go", |phone| !phone.is_connected());
    daemon.start_hub();
    phone.wait("the connection to come back", |phone| phone.is_connected());
    phone.send("say:after the restart");

    phone.wait("the agent's answer", |phone| phone.assistant_text().contains("after the restart"));
    assert!(phone.has("composer"), "still in the chat");
}

#[gpui_kit::test]
fn typing_offers_send_beside_stop_except_while_the_agent_is_stopping(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let finish = hub.hold_stop();
    phone.start_working("work");
    let stop = phone.bounds("stop");

    phone.type_into("composer", "steered");
    assert!(phone.has("send"), "something typed can be sent");
    assert_eq!(phone.bounds("stop"), stop, "Stop stays where it was");
    phone.tap("send");
    phone.wait("the steer in the chat", |p| p.prompts() == ["work", "steered"] && !p.has("send"));
    assert_eq!(phone.bounds("stop"), stop, "so what's under a finger that sent isn't Stop");

    phone.type_into("composer", "next");
    assert!(phone.has("send"));
    phone.tap("stop");
    phone.wait("Stop alone while stopping", |phone| phone.has("stop") && !phone.has("send"));
    assert_eq!(phone.typed(), "next");
    drop(finish);
    phone.wait("the turn to end", |phone| !phone.has("working-line") && phone.has("send") && !phone.has("stop"));
    assert_eq!(phone.typed(), "next");
}

#[gpui_kit::test]
fn opens_a_subagents_work_over_the_chat_and_goes_back_to_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    hub.chat(&workspace.id, SessionStatus::Idle, subagent_chats::subagents(false));
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);

    phone.tap_starting("open-subagent/");
    phone.wait("the subagent's work, with nothing to type into", |phone| {
        phone.subagent_shown() && !phone.has("composer")
    });
    assert!(phone.swipe_back(BackGesturePhase::Committed));
    phone.wait("the chat again", |phone| !phone.subagent_shown() && phone.has("composer"));
}

#[gpui_kit::test]
fn starts_another_chat_from_the_title_and_goes_back_to_the_first_with_what_was_typed_in_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let first = phone.chat_shown().unwrap();
    let mut claims = protocol::capability::Capabilities::default();
    claims.turns.goals = Some(protocol::capability::Claimed {});
    hub.update_session(&first, |s| {
        s.agent_capabilities = Some(protocol::model::RunCapabilities::new(protocol::model::RunId::new(1), claims));
    });
    phone.type_into("composer", "/goal Check the sidebar");
    phone.wait("goal draft", |phone| phone.has("goal"));
    assert!(!phone.has("add-budget"));
    // So the new chat is made after the first, as it would be on a clock that moves.
    hub.advance_clock(1_000);

    phone.tap("chats");
    phone.choose("New chat");
    phone.wait("the new chat, with nothing typed in it", |phone| {
        phone.chat_shown().is_some_and(|shown| shown != first) && phone.typed().is_empty()
    });

    // Both are untitled, and the menu lists the open chats oldest first, as the desktop's tabs are.
    phone.tap("chats");
    phone.choose("Untitled");
    phone.wait("the first chat, with what was typed in it", |phone| {
        phone.chat_shown().as_ref() == Some(&first) && phone.typed() == "/goal Check the sidebar" && phone.has("goal")
    });
}

#[gpui_kit::test]
fn a_draft_typed_in_another_client_shows_in_the_composer(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let chat = phone.chat_shown().unwrap();

    let elsewhere = client_core::Drafts::start(&hub.connect("desktop").unwrap());
    let text = format!("See {}", protocol::link::Link::Session(chat.clone()));
    let draft = protocol::model::DraftToKeep { text: text.clone(), ..Default::default() };
    elsewhere.set(client_core::DraftChange::Composer(chat, draft));

    phone.wait("the other client's draft", |phone| phone.typed() == text);
    assert!(phone.has(("prompt-link", 4usize)), "a complete address in a draft");
}

#[gpui_kit::test]
fn a_reply_is_read_while_its_chat_shows_and_not_while_another_app_is_in_front(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let chat = phone.chat_shown().unwrap();
    let at_the_hub = || hub.session(&chat).unwrap();

    phone.send("first");
    phone.wait("the first reply, read as it comes", |_| {
        let chat = at_the_hub();
        chat.has_reply() && !chat.unread()
    });
    let first = at_the_hub().reply_seq;

    let later = hub.hold_turn_then_say("Done.");
    phone.send("second");
    phone.send_to_back();
    later.open();
    // The phone decides whether it's read as its own record of the chat takes the reply, so any mark it wrongly sent
    // is already queued in `commands()` once the phone has taken the reply.
    phone.wait("the second reply, on the phone", |phone| {
        phone.shown_record().is_some_and(|chat| chat.reply_seq > first)
    });
    phone.wait_for_commands();
    assert!(at_the_hub().unread(), "a reply that came while another app was in front isn't read");

    phone.bring_to_front();
    phone.wait("the second reply, read once the app's in front", |_| !at_the_hub().unread());
}

#[gpui_kit::test]
fn turns_plan_mode_on_and_off_from_the_plus_menu(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let chat = phone.chat_shown().unwrap();
    let planning = || hub.session(&chat).unwrap().mode.plan;

    phone.tap("composer-menu");
    phone.choose("Plan mode");
    // On the phone too, since its menu offers what its record of the chat says, which can come after the hub has it.
    phone.wait("plan mode, as the hub has it", |phone| planning() && phone.has("planning"));
    assert!(phone.has("plan-texture"), "the composer's field is over plan mode's texture");

    phone.tap("composer-menu");
    phone.choose("Plan mode");
    phone.wait("plan mode off again", |phone| !planning() && !phone.has("planning"));
    assert!(!phone.has("plan-texture"), "the texture went with plan mode");
}

#[gpui_kit::test]
fn a_long_press_copies_a_prompt_what_a_call_acted_on_or_code(cx: &mut TestAppContext) {
    const SENT: &str = "Edit the notes, then show me how to say hi.";
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    hub.queue_turn(|mut turn| async move {
        let call = turn.next_id("toolu");
        turn.event(edit(&turn.next_id("msg"), &call, "/workspaces/ledger/notes.txt", "one", "two"));
        turn.event(said(&call, "The file has been updated."));
        turn.say("```sh\necho hi");
    });
    hub.queue_turn(|mut turn| async move {
        let call = turn.next_id("toolu");
        turn.event(command(&turn.next_id("msg"), &call, "echo ran", None));
        turn.event(printed(&call, "ran"));
        turn.say("Ran it.");
    });
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.send(SENT);
    phone.wait("the reply's code block", |phone| phone.found_numbered("codeblock").is_some());

    let bubble = phone.found_starting("bubble/").expect("the prompt");
    phone.press_long(bubble);
    phone.choose("Copy");
    assert_eq!(phone.copied().as_deref(), Some(SENT), "what was typed");

    assert_eq!(phone.expanded("Edit"), Some(false));
    let call = phone.found_starting("call/").expect("the edit's line");
    phone.press_long(call);
    phone.choose("Copy");
    let copied = phone.copied().unwrap_or_default();
    assert!(copied.ends_with("notes.txt"), "the file it edited, not {copied:?}");
    assert_eq!(phone.expanded("Edit"), Some(false), "a long press doesn't open the call");

    let code = phone.found_numbered("codeblock").expect("the code block");
    phone.press_long(code);
    phone.choose("Copy");
    assert_eq!(phone.copied().as_deref(), Some("echo hi"), "its code");

    phone.send("Run it.");
    phone.wait("the command's line", |phone| phone.expanded("Run").is_some());
    phone.tap_labelled("Run");
    phone.wait("the command's call to open", |phone| phone.expanded("Run") == Some(true));
    let command = phone.found_starting("command/").expect("the command, open");
    phone.press_long(command);
    phone.choose("Copy");
    assert_eq!(phone.copied().as_deref(), Some("echo ran"), "the command");
}
