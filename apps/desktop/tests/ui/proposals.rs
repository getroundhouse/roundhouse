#![cfg(test)]

use std::sync::Arc;
use std::time::Duration;

use desktop::workspace_pane::Showing;
use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext};
use parking_lot::Mutex;
use protocol::attachment::{Attachment, AttachmentBytes, MediaType, NewAttachment};
use protocol::event::{EventBody, LinkedImage, TurnOutcome};
use protocol::model::{AttachmentId, OptionPlace, Proposal, ProposalId, Seq, SessionId, SessionStatus};
use protocol::worker::Propose;
use serde_json::json;
use test_hub::TestHub;
use test_hub::events::{first_turn, mcp, mcp_said, replied, text, user_prompt};

use crate::menus::items;
use crate::queue::queued;
use crate::subagents::showing;
use crate::support::{Ui, one_chat, open_on_the_chat, scripted_workspace};

fn id(prefix: &str, suffix: impl std::fmt::Display) -> SharedString {
    format!("{prefix}{suffix}").into()
}

/// The ID of its line's proposal chip, once that shows.
pub(crate) fn a_proposal(hub: &TestHub, ui: &mut Ui<'_>) -> SharedString {
    proposing(hub, ui, "Trains wait a minute.", None)
}

fn proposing(hub: &TestHub, ui: &mut Ui<'_>, context: &str, file: Option<(&str, MediaType, Vec<u8>)>) -> SharedString {
    let mut proposed = spec_screens::proposal_chats::proposed();
    proposed.context = context.into();
    proposed.questions[0].details.clear();
    proposed.questions[0].options.truncate(2);
    let (images, attachments) = file.map_or_default(|(addr, media_type, bytes)| {
        let size_bytes = u64::try_from(bytes.len()).unwrap();
        let id = AttachmentId::from(format!("att-{}", addr.replace('.', "-")));
        let attachment = Attachment { id, name: addr.into(), media_type, size_bytes };
        let linked = LinkedImage { address: addr.into(), attachment: attachment.clone() };
        (vec![linked], vec![NewAttachment { attachment, data: AttachmentBytes::new(bytes) }])
    });
    let chat = ui.active_chat();
    hub.queue_turn(move |mut turn| {
        let (proposed, images, attachments) = (proposed.clone(), images.clone(), attachments.clone());
        async move {
            let (call, title) = (turn.next_id("toolu"), proposed.title.clone());
            turn.event(mcp(&turn.next_id("msg"), &call, "roundhouse", "propose", json!({ "title": title })));
            let (key, call_id) = (turn.next_id("ask").into(), Some(call.clone().into()));
            let asked = Propose { key, call: call_id, proposed, images, attachments };
            let record = turn.ask_hub(asked).await.expect("hub accepts proposal");
            turn.event(mcp_said(&call, &format!("Proposed \"{title}\" as {}.", record.proposal.id), false));
            turn.say("done");
        }
    });
    ui.paste_text("propose");
    ui.press("enter");
    ui.wait_idle_with("the turn to finish", |text| text.contains("done"));
    ui.wait("the proposal's record", |ui| !ui.view().records().proposals(&chat).is_empty());
    let open = id("open-proposal/", &ui.view().records().proposals(&chat)[0].id);
    ui.wait("the line's proposal chip", |ui| ui.has(open.clone()));
    open
}

fn open_tab(ui: &mut Ui<'_>, open: impl Into<ElementId>) {
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
}

fn with_a_proposal(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, SharedString, SessionId) {
    let (hub, mut ui) = scripted_workspace(cx);
    let (open, chat) = (a_proposal(&hub, &mut ui), ui.active_chat());
    (hub, ui, open, chat)
}

fn open_seeded<'a>(cx: &'a mut TestAppContext, context: &str) -> (TestHub, Ui<'a>, SessionId) {
    let call = ("toolu-p1", "prop-1", "Holding a train");
    let (hub, ui, chat) = open_with_propose_calls(cx, &[call]);
    hub.add_proposal(&make_proposal(&ui, &chat, call, context));
    (hub, ui, chat)
}

fn make_proposal(ui: &Ui<'_>, chat: &SessionId, (call, id, title): (&str, &str, &str), context: &str) -> Proposal {
    let session = ui.view().records().session(chat).unwrap().clone();
    let mut first = spec_screens::proposal_chats::first(None);
    (first.call, first.proposed.title, first.proposed.context) = (Some(call.into()), title.into(), context.into());
    first.proposed.questions[0].options.truncate(2);
    Proposal { id: id.into(), ..spec_screens::proposal_chats::proposal(&session, vec![first]) }
}

fn open_with_propose_calls<'a>(
    cx: &'a mut TestAppContext,
    calls: &[(&str, &str, &str)],
) -> (TestHub, Ui<'a>, SessionId) {
    let mut did = Vec::new();
    for (i, (call, id, title)) in calls.iter().enumerate() {
        did.push(mcp(&format!("m{i}"), call, "roundhouse", "propose", json!({ "title": title })));
        did.push(mcp_said(call, &format!("Proposed \"{title}\" as {id}."), false));
    }
    did.extend([text("done", "done"), replied("done", 2, 0.01)]);
    let (hub, chat) = one_chat(SessionStatus::Idle, first_turn(user_prompt("propose"), did));
    let ui = open_on_the_chat(cx, &hub, &chat);
    (hub, ui, chat)
}

#[gpui_kit::test]
fn a_proposal_opens_its_tab_behind_the_chat_and_its_title_brings_it_to_the_front(cx: &mut TestAppContext) {
    let (_hub, mut ui, chat) = open_seeded(cx, "Trains wait a minute.");
    let open = SharedString::from("open-proposal/prop-1");
    ui.wait("the line's proposal chip", |ui| ui.has(open.clone()));
    ui.wait("the tab to open by itself", |ui| ui.has("show-proposal-tab"));
    assert_eq!(showing(&ui), Showing::Chat, "behind the chat");
    let line = open.replace("open-proposal/", "proposed/");
    assert!(ui.has(SharedString::from(line)), "a line that doesn't open, since the tab shows what it would");
    // As clicking an answer's proposal title does before the proposal's record has come.
    let pane = ui.pane().unwrap();
    ui.cx.update_entity(&pane, |pane, cx| pane.open_proposal_tab(chat, &"not-come-yet".into(), true, cx));
    assert_eq!(showing(&ui), Showing::Chat, "not the tab, with another proposal in it");

    open_tab(&mut ui, open);

    assert_eq!(items(&ui, "File")[5], "Close Proposal Tab", "⌘W closes the tab, not the chat behind it");
    let outline = |part: u64| ElementId::NamedInteger("proposal-outline".into(), part);
    // The context, the question, its two options and the recommendation.
    assert!(ui.has(outline(4)) && !ui.has(outline(5)), "a part of the outline for each part of the page");
    ui.press("secondary-w");
    assert_eq!(showing(&ui), Showing::Chat);
    assert!(!ui.has("show-proposal-tab"));
}

#[gpui_kit::test]
fn a_proposals_file_link_opens_in_its_workspace(cx: &mut TestAppContext) {
    let (_hub, mut ui, _chat) = open_seeded(cx, "[Timetable](docs/timetable.md)");
    ui.wait("the proposal tab", |ui| ui.has("show-proposal-tab"));
    ui.click("show-proposal-tab");
    let link = ElementId::NamedInteger("file-link/docs/timetable.md".into(), 0);
    ui.wait("the file chip in the proposal", |ui| ui.has(link.clone()));
    ui.click(link);
    ui.wait("the timetable in the file tab", |ui| {
        ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()).as_deref() == Some("docs/timetable.md")
    });
    assert_eq!(ui.cx.opened_url(), None);
}

#[gpui_kit::test]
fn an_image_a_proposal_points_to_in_the_worktree_is_drawn_on_its_page(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let drawing = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="140"><rect width="80" height="140" fill="#3a6"/></svg>"##;
    let file = Some(("flow.svg", MediaType::Svg, drawing.as_bytes().to_vec()));
    let open = proposing(&hub, &mut ui, "Trains wait a minute.\n\n![How it flows](flow.svg)", file);
    open_tab(&mut ui, open);

    ui.wait("the drawing, from the hub", |ui| ui.shown("linked-image/").len() == 1);
    let image = ui.shown("linked-image/").remove(0);
    let drawn = ui.bounds(image);
    assert_eq!(drawn.size.height, gpui_kit::px(140.0), "at the size it says: {drawn:?}");
}

#[gpui_kit::test]
fn a_video_a_proposal_points_to_in_the_worktree_plays_on_its_page(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let file = Some(("demo.webm", MediaType::Webm, video::fixtures::TWO_SECONDS.to_vec()));
    let open = proposing(&hub, &mut ui, "Trains wait a minute.\n\n![The demo](demo.webm)", file);
    open_tab(&mut ui, open);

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

#[gpui_kit::test]
fn a_diagram_in_a_proposal_is_drawn_on_its_page_and_opens_in_the_view_that_zooms(cx: &mut TestAppContext) {
    let (_hub, mut ui, _chat) =
        open_seeded(cx, "Trains wait a minute.\n\n```mermaid\nflowchart TD\n  A[Wait] --> B[Go]\n```");
    let open = SharedString::from("open-proposal/prop-1");
    ui.wait("the line's proposal chip", |ui| ui.has(open.clone()));
    open_tab(&mut ui, open);

    ui.wait("the diagram", |ui| ui.shown("diagram/").len() == 1);
    let diagram = ui.shown("diagram/").remove(0);
    assert!(ui.bounds(diagram.clone()).size.height > gpui_kit::px(80.0), "two boxes, one under the other");

    ui.click(diagram);

    assert!(ui.has_dialog() && ui.has(image_view::IMAGE_ID), "a click opens it in the view an image zooms in");
    let fitted = ui.bounds(image_view::IMAGE_ID);
    ui.press("secondary-=");
    assert!(ui.bounds(image_view::IMAGE_ID).size.width > fitted.size.width, "where the keys zoom it");
    ui.press("escape");
    assert!(!ui.has_dialog(), "and Escape closes it");
}

#[gpui_kit::test]
fn the_proposal_tab_closes_with_its_chat(cx: &mut TestAppContext) {
    let (_hub, mut ui, open, chat) = with_a_proposal(cx);
    open_tab(&mut ui, open);

    ui.close_from_tab(&chat);

    ui.wait("the tab to close with its chat", |ui| {
        ui.cx.read_entity(&ui.pane().unwrap(), |p, cx| p.proposal_tab(cx).is_none())
    });
    assert_eq!(showing(&ui), Showing::Chat);
}

#[gpui_kit::test]
fn an_answer_chosen_in_the_tab_is_sent_and_drawn_in_the_chat_as_the_proposals_line(cx: &mut TestAppContext) {
    let (_hub, mut ui, open, chat) = with_a_proposal(cx);
    open_tab(&mut ui, open);
    assert!(ui.off("send-proposal-answer"), "nothing's chosen yet");

    ui.click("choose-0-1");
    ui.click("send-proposal-answer");

    let answered = |ui: &mut Ui<'_>| ui.view().records().proposals(&chat)[0].current.choice().cloned();
    ui.wait("the answer's record", |ui| answered(ui).is_some());
    assert_eq!(answered(&mut ui).unwrap().chosen, [OptionPlace(1)]);
    assert!(!ui.has("choose-0-0"), "once it's answered, only what was chosen says so");
    ui.click("proposal-band-chat");
    ui.wait("the chat", |ui| showing(ui) == Showing::Chat);
    let prop_id = ui.view().records().proposals(&chat)[0].id.clone();
    let answered_event = |ui: &mut Ui<'_>| {
        ui.events().into_iter().find_map(|e| match e.body {
            EventBody::UserPrompt { client_msg_id: Some(m), from, .. } if from.responds_to() == Some(&prop_id) => {
                Some((e.seq, m))
            }
            _ => None,
        })
    };
    ui.wait("the prompt that told the agent", |ui| answered_event(ui).is_some());
    let (seq, message) = answered_event(&mut ui).unwrap();
    ui.wait("its line", |ui| ui.has(id("answered-proposal/", seq)));
    assert!(!ui.has(id("bubble/prompt/", message)), "not as the person's prompt");
    ui.wait("it says what was chosen", |ui| !ui.labelled("You answered Holding a train: B · The train").is_empty());
    assert!(!ui.labelled("Prompt 1 of 1").is_empty(), "and not counted among the person's prompts");
    open_tab(&mut ui, id("open-response/", seq));
    assert_eq!(tab_shows(&ui), Some(prop_id));
}

fn tab_shows(ui: &Ui<'_>) -> Option<ProposalId> {
    ui.cx.read_entity(&ui.pane().unwrap(), desktop::workspace_pane::WorkspacePane::proposal_tab)
}

#[gpui_kit::test]
fn a_new_proposal_takes_the_tabs_place_only_where_nothing_is_lost(cx: &mut TestAppContext) {
    let calls = [
        ("toolu-p1", "prop-1", "Holding a train"),
        ("toolu-p2", "prop-2", "Clearing a platform"),
        ("toolu-p3", "prop-3", "Closing a line"),
        ("toolu-p4", "prop-4", "Opening a line"),
    ];
    let (hub, mut ui, chat) = open_with_propose_calls(cx, &calls);
    let send_proposal = |ui: &mut Ui<'_>, idx: usize| -> ProposalId {
        hub.add_proposal(&make_proposal(ui, &chat, calls[idx], "Trains wait a minute."));
        calls[idx].1.into()
    };
    send_proposal(&mut ui, 0);
    ui.wait("the tab to open by itself", |ui| ui.has("show-proposal-tab"));

    let second = send_proposal(&mut ui, 1);
    ui.wait("the second to take the place of the first, behind the chat", |ui| tab_shows(ui) == Some(second.clone()));
    let open = id("open-proposal/", &second);
    ui.wait("the second's line, which the record can come before", |ui| ui.has(open.clone()));
    open_tab(&mut ui, open);

    let third = send_proposal(&mut ui, 2);
    let pane = ui.pane().unwrap();
    ui.wait("the pane to have the third, with the tab in front", |ui| {
        ui.cx.read_entity(&pane, |pane, _| pane.has_proposal(&chat, &third))
    });
    ui.click("proposal-band-chat");
    ui.wait("the third's line, once the pane has it", |ui| ui.has(id("open-proposal/", &third)));
    assert_eq!(tab_shows(&ui), Some(second.clone()), "not over the tab in front");

    open_tab(&mut ui, id("open-proposal/", &second));
    ui.click("choose-0-0");
    ui.click("proposal-band-chat");
    ui.wait("the chat", |ui| showing(ui) == Showing::Chat);
    let fourth = send_proposal(&mut ui, 3);
    ui.wait("the fourth's line", |ui| ui.has(id("open-proposal/", &fourth)));
    assert_eq!(tab_shows(&ui), Some(second), "not over what's chosen and not sent");
}

fn send_an_answer(ui: &mut Ui<'_>, open: SharedString) {
    open_tab(ui, open);
    ui.click("choose-0-1");
    ui.click("send-proposal-answer");
    ui.click("proposal-band-chat");
}

fn told(ui: &mut Ui<'_>) -> Option<Seq> {
    ui.events().into_iter().find_map(|e| match &e.body {
        EventBody::UserPrompt { from, .. } if !from.is_person() => Some(e.seq),
        _ => None,
    })
}

fn work_until(
    hub: &TestHub,
    ui: &mut Ui<'_>,
    chat: &SessionId,
    steer: bool,
    dropped: Option<Arc<Mutex<Option<Seq>>>>,
) -> test_hub::AgentGate {
    let done = hub.gate();
    let turn_done = done.clone();
    hub.queue_turn(move |mut turn| {
        let (done, dropped) = (turn_done.clone(), dropped.clone());
        async move {
            if turn.wait(&done).await {
                if steer {
                    let _ = turn.next_steer().await;
                }
            } else if let Some(seq) = dropped.and_then(|d| *d.lock()) {
                turn.event(EventBody::PromptDropped { prompt: seq });
                turn.end(TurnOutcome::Cancelled, None);
            }
        }
    });
    hub.connect("test").unwrap().session_prompt(chat, "work", None).unwrap();
    ui.wait("the agent to start working", |ui| ui.session_status() == Some(SessionStatus::Running));
    done
}

#[gpui_kit::test]
fn an_answer_given_while_the_agent_works_is_sent_into_its_turn(cx: &mut TestAppContext) {
    let (hub, mut ui, open, chat) = with_a_proposal(cx);
    let done = work_until(&hub, &mut ui, &chat, true, None);

    send_an_answer(&mut ui, open);

    ui.wait("the prompt that told the agent, while it works", |ui| told(ui).is_some());
    let seq = told(&mut ui).unwrap();
    // The record comes separately from the event, and an empty queue from before the answer can still be showing.
    ui.wait("the chat's record to catch up and show an empty queue", |ui| {
        ui.view().records().session(&chat).is_some_and(|s| s.last_seq >= seq && s.queued.is_empty())
    });
    assert_eq!(ui.session_status(), Some(SessionStatus::Running), "sent into the turn, not after it");
    ui.wait("its line in the chat", |ui| ui.has(id("answered-proposal/", seq)));
    done.open();
    ui.wait("the agent to take it", |ui| {
        ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| {
            t.log()
                .item(protocol::client::reader::ItemId { seq, member: 0 })
                .is_some_and(|item| matches!(item.delivery, protocol::client::reader::Delivery::Taken(_)))
        })
    });
    let non_person =
        |e: &protocol::event::SessionEvent| matches!(&e.body, EventBody::UserPrompt { from, .. } if !from.is_person());
    assert_eq!(ui.events().into_iter().filter(non_person).count(), 1, "the agent is told once");
}

#[gpui_kit::test]
fn an_answer_the_agent_never_got_says_so(cx: &mut TestAppContext) {
    let (hub, mut ui, open, chat) = with_a_proposal(cx);
    let dropped = Arc::new(Mutex::new(None));
    let done = work_until(&hub, &mut ui, &chat, false, Some(Arc::clone(&dropped)));
    send_an_answer(&mut ui, open);
    ui.wait("the prompt that told the agent", |ui| told(ui).is_some());
    let seq = told(&mut ui).unwrap();
    *dropped.lock() = Some(seq);

    hub.connect("test").unwrap().session_cancel(&chat).unwrap();

    ui.wait("its line to say the agent never got it", |ui| ui.has(id("answer-never-got/", seq)));
    let kept = ui.view().records().proposals(&chat)[0].current.response.is_some();
    assert!(kept, "the proposal keeps the answer, for the agent to read");
    done.open();
}

#[gpui_kit::test]
fn an_answer_given_while_the_queue_is_held_waits_there_and_can_be_taken_back(cx: &mut TestAppContext) {
    let (hub, mut ui, open, chat) = with_a_proposal(cx);
    let done = work_until(&hub, &mut ui, &chat, false, None);
    hub.connect("test").unwrap().session_cancel(&chat).unwrap();
    ui.wait("the queue held", |ui| crate::queue::held(ui));
    done.open();

    send_an_answer(&mut ui, open.clone());

    ui.wait("the answer in the queue", |ui| queued(ui).len() == 1);
    let message = queued(&ui)[0].client_msg_id.clone();
    ui.wait("its row", |ui| ui.has(id("queued-", &message)));
    assert!(!ui.has(id("edit-queued-", &message)), "not edited, since the hub wrote it");
    ui.hover(id("queued-", &message));
    ui.click(id("remove-queued-", &message));
    let answered = |ui: &mut Ui<'_>| ui.view().records().proposals(&chat)[0].current.response.is_some();
    ui.wait("the answer taken back with it", |ui| queued(ui).is_empty() && !answered(ui));
    open_tab(&mut ui, open);
    ui.click("send-proposal-answer");
    ui.wait("the same answer queued again", |ui| queued(ui).len() == 1 && answered(ui));
    assert!(told(&mut ui).is_none(), "the agent's told nothing while the queue's held");
}
