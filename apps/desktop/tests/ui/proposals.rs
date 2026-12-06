#![cfg(test)]

use std::time::Duration;

use desktop::workspace_pane::Showing;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::event::EventBody;
use protocol::model::{OptionPlace, SessionStatus};

use crate::queue::queued;
use crate::subagents::{a_subagent_for, showing};
use crate::support::{Gate, Stack, Ui};
use crate::tools::in_a_new_workspace;

/// What the fake agent proposes: one question with two options, the first recommended.
const PROPOSE: &str = r#"mcp:propose {"title":"Holding a train","context":"Trains wait a minute.","questions":[{"header":"Holding","question":"Where does the wait live?","options":[{"label":"The signal","description":"It counts down."},{"label":"The train"}],"recommended":"A","why":"It survives a restart."}]}"#;

/// The ID of its line's Open, once that shows.
pub(crate) fn a_proposal(ui: &mut Ui<'_>) -> SharedString {
    proposing(ui, PROPOSE)
}

fn proposing(ui: &mut Ui<'_>, propose: &str) -> SharedString {
    let chat = ui.active_chat();
    ui.paste_text(&format!("{propose}; say:done"));
    ui.press("enter");
    ui.wait_idle_with("the turn to finish", |text| text.contains("done"));
    ui.wait("the proposal's record", |ui| !ui.view().records().proposals(&chat).is_empty());
    let id = ui.view().records().proposals(&chat)[0].id.clone();
    let open = SharedString::from(format!("open-proposal/{id}"));
    ui.wait("the line's Open", |ui| ui.has(open.clone()));
    open
}

#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "a-picture-a-video-or-a-diagram-in-the-proposal-shows-on-its-page-as-one-in-a-reply-does"
)]
#[gpui_kit::test]
fn an_image_a_proposal_points_to_in_the_worktree_is_drawn_on_its_page(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    let workspace = ui.new_workspace();
    let drawing = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="140"><rect width="80" height="140" fill="#3a6"/></svg>"##;
    std::fs::write(ui.worktree(&workspace).join("flow.svg"), drawing).unwrap();
    let propose = PROPOSE.replace("Trains wait a minute.", "Trains wait a minute.\\n\\n![How it flows](flow.svg)");

    let open = proposing(&mut ui, &propose);
    std::fs::write(ui.worktree(&workspace).join("flow.svg"), drawing.replace("140", "60")).unwrap();
    ui.click(open);

    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    ui.wait("the drawing, from the hub", |ui| ui.shown("linked-image/").len() == 1);
    let image = ui.shown("linked-image/").remove(0);
    let drawn = ui.bounds(image);
    assert_eq!(drawn.size.height, gpui_kit::px(140.), "as it was when the agent proposed: {drawn:?}");
}

#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "a-picture-a-video-or-a-diagram-in-the-proposal-shows-on-its-page-as-one-in-a-reply-does"
)]
#[gpui_kit::test]
fn a_video_a_proposal_points_to_in_the_worktree_plays_on_its_page(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    let workspace = ui.new_workspace();
    std::fs::write(ui.worktree(&workspace).join("demo.webm"), video::fixtures::TWO_SECONDS).unwrap();
    let propose = PROPOSE.replace("Trains wait a minute.", "Trains wait a minute.\\n\\n![The demo](demo.webm)");

    let open = proposing(&mut ui, &propose);
    ui.click(open);

    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    ui.wait("the video's still, from the hub", |ui| !ui.labelled("Play").is_empty());
    assert!(ui.texts_shown().contains("0:00 / 0:02"), "how long it is, from the file");
    ui.click_labelled("Play", 0);
    assert_eq!(ui.labelled("Pause").len(), 1, "playing");
    // A frame drawn a little later each time, as a display would while it plays.
    ui.wait("a second in", |ui| {
        ui.play(Duration::from_millis(120));
        ui.texts_shown().contains("0:01 / 0:02")
    });
}

#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "the-proposal-tab-covers-the-chat-and-its-composer-until-you-click-a-chat-s-tab"
)]
#[gpui_kit::test]
fn the_proposal_tab_closes_with_its_chat(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);
    let open = a_proposal(&mut ui);
    let chat = ui.active_chat();
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);

    ui.close_from_tab(&chat);

    ui.wait("the tab to close with its chat", |ui| {
        ui.cx.read_entity(&ui.pane().unwrap(), |p, cx| p.proposal_tab(cx).is_none())
    });
    assert_eq!(showing(&ui), Showing::Chat);
}

#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "a-workspace-has-one-proposal-tab-which-shows-one-proposal-at-a-time"
)]
#[gpui_kit::test]
fn the_proposal_tab_sits_just_after_the_subagent_tab_and_ctrl_tab_comes_to_it(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);
    let chat = ui.active_chat();
    let subagent = a_subagent_for(&mut ui, "List what's here");
    a_proposal(&mut ui);
    ui.wait("the proposal tab, opened by itself", |ui| ui.has("show-proposal-tab"));
    ui.click(subagent);
    ui.wait("the subagent tab", |ui| showing(ui) == Showing::Subagent);

    let lefts = ["show-subagent-tab".to_string(), "show-proposal-tab".to_string(), format!("chat-{chat}")]
        .map(|tab| ui.bounds(SharedString::from(tab)).left());
    ui.press("ctrl-tab");
    let after_the_subagent_tab = showing(&ui);
    ui.press("ctrl-tab");

    assert!(lefts.is_sorted(), "the subagent tab, the proposal tab, then the chat, left to right: {lefts:?}");
    assert_eq!(after_the_subagent_tab, Showing::Proposal);
    assert_eq!((showing(&ui), ui.active_chat()), (Showing::Chat, chat), "and then the chat");
}

#[spec_link::spec(
    "proposals/in-the-chat.md",
    "your-answer-shows-in-the-chat-as-a-line-like-the-proposal-s-rather-than-as-a-prompt-you-typed"
)]
#[spec_link::spec(
    "proposals.md",
    "the-chat-never-shows-your-answer-as-a-prompt-you-typed-and-never-makes-its-title-from-it"
)]
#[spec_link::spec(
    "proposals/answering.md",
    "a-bar-at-the-foot-of-the-tab-has-a-box-for-a-note-to-the-agent-what-you-ve-chosen-for-each-question-another-round-and-send"
)]
#[spec_link::spec(
    "proposals/answering.md",
    "once-you-ve-answered-the-bar-says-what-you-chose-with-your-note-and-only-the-option-you-chose-keeps-its-button-as-chosen"
)]
#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "the-tab-is-a-page-about-one-proposal-with-a-band-along-its-top-that-names-the-chat-it-s-from-and-the-proposal-s-title"
)]
#[gpui_kit::test]
fn an_answer_chosen_in_the_tab_is_sent_and_drawn_in_the_chat_as_the_proposals_line(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);
    let open = a_proposal(&mut ui);
    let chat = ui.active_chat();
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    assert!(ui.off("send-proposal-answer"), "nothing's chosen yet");

    ui.click("choose-0-1");
    ui.click("send-proposal-answer");

    let answered = |ui: &mut Ui<'_>| ui.view().records().proposals(&chat)[0].current.choice().cloned();
    ui.wait("the answer's record", |ui| answered(ui).is_some());
    let answered = answered(&mut ui).unwrap();
    assert_eq!(answered.chosen, [OptionPlace(1)]);
    assert!(!ui.has("choose-0-0"), "once it's answered, only what was chosen says so");
    assert_eq!(ui.label("choose-0-1").as_deref(), Some("Chosen"), "and keeps its button");
    ui.click("proposal-band-chat");
    ui.wait("the chat", |ui| showing(ui) == Showing::Chat);
    let id = ui.view().records().proposals(&chat)[0].id.clone();
    let told = |ui: &mut Ui<'_>| {
        ui.events().into_iter().find_map(|event| match event.body {
            EventBody::UserPrompt { client_msg_id: Some(message), from, .. } if from.responds_to() == Some(&id) => {
                Some((event.seq, message))
            }
            _ => None,
        })
    };
    ui.wait("the prompt that told the agent", |ui| told(ui).is_some());
    let (seq, message) = told(&mut ui).unwrap();
    ui.wait("its line", |ui| ui.has(SharedString::from(format!("answered-proposal/{seq}"))));
    assert!(!ui.has(SharedString::from(format!("bubble/prompt/{message}"))), "not as the person's prompt");
    let said = "Answered Holding a train: Chose B, The train";
    ui.wait("it says what was chosen", |ui| !ui.labelled(said).is_empty());
    let answered_line = ui.bounds(SharedString::from(format!("answered-proposal/{seq}")));
    let proposed_line = ui.bounds(SharedString::from(format!("proposed/{id}")));
    assert!(answered_line.top() > proposed_line.top(), "where the agent took it, after the proposal");
    ui.wait("its mark in the outline", |ui| !ui.labelled("Answered Holding a train").is_empty());
    assert!(!ui.labelled("Prompt 1 of 1").is_empty(), "and not counted among the person's prompts");
    ui.click(SharedString::from(format!("open-response/{seq}")));
    ui.wait("the proposal tab, from the answer's Open", |ui| showing(ui) == Showing::Proposal);
}

fn send_an_answer(ui: &mut Ui<'_>, open: SharedString) {
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    ui.click("choose-0-1");
    ui.click("send-proposal-answer");
    ui.click("proposal-band-chat");
}

fn told(ui: &mut Ui<'_>) -> Option<protocol::model::Seq> {
    ui.events().into_iter().find_map(|event| match &event.body {
        EventBody::UserPrompt { from, .. } if !from.is_person() => Some(event.seq),
        _ => None,
    })
}

#[spec_link::spec("proposals.md", "your-answer-goes-to-the-agent-at-once-even-while-it-s-working")]
#[gpui_kit::test]
fn an_answer_given_while_the_agent_works_is_sent_into_its_turn(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);
    let open = a_proposal(&mut ui);
    let chat = ui.active_chat();
    let done = Gate::new(&stack, "answer-steers");
    stack.client().session_prompt(&chat, &format!("hang-until:{done}"), None).unwrap();
    ui.wait("the agent to start working", |ui| ui.session_status() == Some(SessionStatus::Running));

    send_an_answer(&mut ui, open);

    ui.wait("the prompt that told the agent, while it works", |ui| told(ui).is_some());
    let seq = told(&mut ui).unwrap();
    // The record comes separately from the event, and an empty queue from before the answer can still be showing.
    ui.wait("the chat's record to catch up and show an empty queue", |ui| {
        ui.view().records().session(&chat).is_some_and(|session| session.last_seq >= seq && session.queued.is_empty())
    });
    assert_eq!(ui.session_status(), Some(SessionStatus::Running), "sent into the turn, not after it");
    ui.wait("its line in the chat", |ui| ui.has(SharedString::from(format!("answered-proposal/{seq}"))));
    done.open();
    let taken = |ui: &mut Ui<'_>| {
        ui.events().into_iter().any(|event| matches!(event.body, EventBody::PromptTaken { prompt } if prompt == seq))
    };
    ui.wait("the agent to take it", taken);
    let answers = ui
        .events()
        .into_iter()
        .filter(|event| matches!(&event.body, EventBody::UserPrompt { from, .. } if !from.is_person()));
    assert_eq!(answers.count(), 1, "the agent is told once");
}

#[spec_link::spec(
    "proposals.md",
    "if-the-agent-never-reads-your-answer-such-as-when-you-stop-it-first-the-answer-s-line-in-the-chat-says-the-agent-never-got-it"
)]
#[gpui_kit::test]
fn an_answer_the_agent_never_got_says_so(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);
    let open = a_proposal(&mut ui);
    let chat = ui.active_chat();
    let done = Gate::new(&stack, "answer-dropped");
    stack.client().session_prompt(&chat, &format!("hang-until:{done}"), None).unwrap();
    ui.wait("the agent to start working", |ui| ui.session_status() == Some(SessionStatus::Running));
    send_an_answer(&mut ui, open);
    ui.wait("the prompt that told the agent", |ui| told(ui).is_some());
    let seq = told(&mut ui).unwrap();

    stack.client().session_cancel(&chat).unwrap();

    ui.wait("its line to say the agent never got it", |ui| {
        ui.has(SharedString::from(format!("answer-never-got/{seq}")))
    });
    let answered = ui.view().records().proposals(&chat)[0].current.response.is_some();
    assert!(answered, "the proposal keeps the answer, for the agent to read");
    done.open();
}

#[spec_link::spec(
    "proposals.md",
    "while-the-chat-s-queue-is-held-such-as-after-you-stop-the-agent-your-answer-waits-in-the-queue"
)]
#[gpui_kit::test]
fn an_answer_given_while_the_queue_is_held_waits_there_and_can_be_taken_back(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);
    let open = a_proposal(&mut ui);
    let chat = ui.active_chat();
    let done = Gate::new(&stack, "answer-held");
    stack.client().session_prompt(&chat, &format!("hang-until:{done}"), None).unwrap();
    ui.wait("the agent to start working", |ui| ui.session_status() == Some(SessionStatus::Running));
    stack.client().session_cancel(&chat).unwrap();
    ui.wait("the queue held", |ui| crate::queue::held(ui));
    done.open();

    send_an_answer(&mut ui, open.clone());

    ui.wait("the answer in the queue", |ui| queued(ui).len() == 1);
    let message = queued(&ui)[0].client_msg_id.clone();
    ui.wait("its row", |ui| ui.has(SharedString::from(format!("queued-{message}"))));
    assert!(!ui.has(SharedString::from(format!("edit-queued-{message}"))), "not edited, since the hub wrote it");
    ui.hover(SharedString::from(format!("queued-{message}")));
    ui.click(SharedString::from(format!("remove-queued-{message}")));
    let answered = |ui: &mut Ui<'_>| ui.view().records().proposals(&chat)[0].current.response.is_some();
    ui.wait("the answer taken back with it", |ui| queued(ui).is_empty() && !answered(ui));
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    assert_eq!(ui.label("choose-0-1").as_deref(), Some("Chosen"), "what was chosen is still chosen");
    ui.click("choose-0-0");
    ui.click("send-proposal-answer");
    ui.wait("the changed answer queued", |ui| queued(ui).len() == 1 && answered(ui));
    let chosen = ui.view().records().proposals(&chat)[0].current.choice().unwrap().chosen.clone();
    assert_eq!(chosen, [OptionPlace(0)], "changed before it was sent again");
    assert!(told(&mut ui).is_none(), "the agent's told nothing while the queue's held");
}
