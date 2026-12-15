#![cfg(test)]

use gpui_kit::{BackGesturePhase, TestAppContext};
use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::by_text;
use protocol::capability::calls::Call;
use protocol::fixtures::{question, typed_command};
use protocol::model::{OptionPlace, SessionStatus};
use spec_screens::{proposal_chats, subagent_chats};
use test_hub::events::{command, edit, printed, said};
use test_hub::{TestHub, ask_about_call};

use crate::support::{Phone, TestDaemon, a_workspace, id};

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
    assert!(phone.has("hub"), "the list");
    assert!(!phone.swipe_back(BackGesturePhase::Committed), "which has nothing to go back to");
}

#[gpui_kit::test]
fn the_chats_header_names_the_workspace_as_its_record_does(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    assert_eq!(phone.chat_title().as_deref(), Some(workspace.label()));

    hub.connect("desktop").unwrap().workspace_rename(&workspace.id, "Renamed on the desktop").unwrap();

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
fn stops_the_agent_and_steers_once_something_is_typed(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    hub.queue_turn(|mut turn| async move { while turn.next_steer().await.is_some() {} });
    phone.send("work");
    phone.wait("Stop", |phone| phone.has("stop") && !phone.has("send"));

    let stop = phone.bounds("stop");

    phone.type_into("composer", "steered");
    assert!(phone.has("send"), "something typed can be sent");
    assert_eq!(phone.bounds("stop"), stop, "Stop stays where it was");
    phone.tap("send");
    phone.wait("the steer, in the chat while the agent works", |phone| {
        phone.prompts().iter().any(|prompt| prompt.ends_with("steered")) && !phone.has("send")
    });
    assert_eq!(phone.bounds("stop"), stop, "so what's under a finger that sent isn't Stop");

    phone.tap("stop");
    phone.wait("the turn to end", |phone| !phone.has("working-line") && phone.has("send"));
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
fn a_proposal_chip_in_a_reply_opens_the_other_chats_proposal(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let other = hub.chat(&workspace.id, SessionStatus::Idle, proposal_chats::events());
    let proposal = proposal_chats::proposal(&hub.session(&other).unwrap(), vec![proposal_chats::first(None)]);
    hub.add_proposal(&proposal);
    hub.advance_clock(1_000);
    let link = protocol::link::Link::Proposal(proposal.id);
    hub.chat(
        &workspace.id,
        SessionStatus::Idle,
        vec![
            test_hub::events::user_prompt("What’s next?"),
            test_hub::events::text("reply", &format!("See [the decision]({link}).")),
        ],
    );
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.tap_starting("chip/roundhouse://proposal/");
    phone.wait("the proposal over its chat", |phone| {
        phone.chat_shown().as_ref() == Some(&other) && phone.has("send-proposal-answer")
    });
    phone.tap("back");
    phone.wait("the proposal’s chat", |phone| phone.chat_shown().as_ref() == Some(&other) && phone.has("composer"));
}

#[gpui_kit::test]
fn a_written_proposal_answer_on_the_phone_leaves_the_other_question_undecided(cx: &mut TestAppContext) {
    use protocol::model::{ProposalPart, Response};
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let chat = hub.chat(&workspace.id, SessionStatus::Idle, proposal_chats::events());
    let session = hub.session(&chat).unwrap();
    let proposal = proposal_chats::proposal(&session, vec![proposal_chats::short_proposal()]);
    hub.add_proposal(&proposal);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.tap_starting("open-proposal/");
    phone.wait("the proposal", |phone| phone.has("proposal-written-0"));
    phone.type_into("proposal-written-0", "Ask dispatch.");
    phone.tap("send-proposal-answer");
    phone.wait("the reply", |phone| !phone.has("send-proposal-answer"));
    let response = hub.proposal(&proposal.id).unwrap().current.response;
    let Some(Response::Replied(reply)) = response else { panic!("{response:?}") };
    assert_eq!(reply.answers, [ProposalPart::Written { text: "Ask dispatch.".into() }, ProposalPart::Undecided]);
    assert!(reply.note.is_empty());
}

#[gpui_kit::test]
fn answers_a_proposal_over_the_chat_keeping_what_was_chosen_while_back_in_the_chat(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let chat = hub.chat(&workspace.id, SessionStatus::Idle, proposal_chats::events());
    // Short enough that its options are all on the screen.
    let mut revision = proposal_chats::first(None);
    let proposed = &mut revision.proposed;
    proposed.context = "Trains wait a minute.".into();
    proposed.questions[0].details.clear();
    proposed.questions[0].options.truncate(2);
    hub.add_proposal(&proposal_chats::proposal(&hub.session(&chat).unwrap(), vec![revision]));
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.tap_starting("open-proposal/");
    phone.wait("the proposal", |phone| phone.has("send-proposal-answer") && !phone.has("composer"));
    phone.tap("choose-0-1");

    phone.tap("back");
    phone.wait("the chat again", |phone| phone.has("composer"));
    phone.tap_starting("open-proposal/");
    phone.wait("the proposal again", |phone| phone.has("send-proposal-answer"));
    // Send does nothing until something's chosen, so the answer going is what was chosen being kept.
    phone.tap("send-proposal-answer");
    phone.wait("the answer, after which only what was chosen says so", |phone| !phone.has("choose-0-0"));
    let answered = hub.proposal(&proposal_chats::ID.into()).and_then(|p| p.current.choice().cloned());
    assert_eq!(answered.map(|answer| answer.chosen), Some(vec![OptionPlace(1)]), "as the hub has it");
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
    let draft =
        protocol::model::DraftToKeep { text: "typed on the desktop".into(), files: Vec::new(), ..Default::default() };
    elsewhere.set(client_core::DraftChange::Composer(chat, draft));

    phone.wait("the other client's draft", |phone| phone.typed() == "typed on the desktop");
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
    // The phone decides whether it's read as its own record of the chat takes the reply, so a mark it shouldn't send
    // goes then, and reaches the hub within the bound.
    phone.wait("the second reply, on the phone", |phone| {
        phone.shown_record().is_some_and(|chat| chat.reply_seq > first)
    });
    waiting::thread::for_what_mustnt_happen(std::time::Duration::from_millis(300));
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
