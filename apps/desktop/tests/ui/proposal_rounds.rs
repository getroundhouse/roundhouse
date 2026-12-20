#![cfg(test)]

use client_transcript::ProposalView;
use desktop::workspace_pane::Showing;
use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext};
use protocol::model::{
    OptionLetter, OptionPlace, ProposalId, ProposalOption, ProposalQuestion, Proposed, Recommendation, Response,
    RevisionNumber,
};
use protocol::worker::{Revise, Withdraw};
use serde_json::json;
use test_hub::TestHub;
use test_hub::events::{mcp, mcp_said};

use crate::proposals::a_proposal;
use crate::subagents::showing;
use crate::support::{Ui, scripted_workspace};

#[gpui_kit::test]
fn a_note_alone_is_a_reply_and_doesnt_request_a_revision(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let open = a_proposal(&hub, &mut ui);
    let chat = ui.active_chat();
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    assert!(ui.off("send-proposal-answer"), "nothing's written yet");

    ui.click("proposal-note");
    ui.input("Could the board own it?");
    ui.wait("Send, once the note says something", |ui| !ui.off("send-proposal-answer"));
    ui.click("send-proposal-answer");

    let asked = |ui: &mut Ui<'_>| ui.view().records().proposals(&chat)[0].current.response.clone();
    ui.wait("the request's record", |ui| asked(ui).is_some());
    let Some(Response::Replied(reply)) = asked(&mut ui) else { panic!("{:?}", asked(&mut ui)) };
    assert_eq!(reply.note, "Could the board own it?");
    assert_eq!(reply.answers, [protocol::model::ProposalPart::Undecided]);
    ui.wait("the receipt", |ui| !ui.has("send-proposal-answer"));
    assert!(!ui.has("proposal-another-round"));
    assert!(!ui.has("choose-0-0"), "nothing to choose after sending");
    ui.click("proposal-band-chat");
    ui.wait("the chat", |ui| showing(ui) == Showing::Chat);
    let replied = "You replied to Holding a train: Note only";
    ui.wait("the reply's line", |ui| !ui.labelled(replied).is_empty());
    ui.wait("its mark in the outline", |ui| !ui.labelled("Replied Holding a train").is_empty());
}

#[gpui_kit::test]
fn switching_back_to_a_written_answer_keeps_the_words_and_sends_them_apart_from_the_note(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let open = a_proposal(&hub, &mut ui);
    let chat = ui.active_chat();
    ui.click(open);
    let field = "proposal-written-0";
    ui.wait("the answer field", |ui| ui.has(field));
    ui.click(outline(4));
    ui.click(field);
    ui.input("Keep it in dispatch.");
    ui.wait("Send after writing", |ui| !ui.off("send-proposal-answer"));
    ui.click(outline(1));
    ui.click("choose-0-0");
    ui.click("choose-0-0");
    assert!(ui.off("send-proposal-answer"), "the draft stays out of the reply until selected again");
    ui.click(outline(4));
    ui.click(field);
    ui.click("proposal-note");
    ui.input("I can try it tomorrow.");
    ui.click("send-proposal-answer");

    let asked = |ui: &mut Ui<'_>| ui.view().records().proposals(&chat)[0].current.response.clone();
    ui.wait("the answer's record", |ui| asked(ui).is_some());
    let Some(Response::Replied(reply)) = asked(&mut ui) else { panic!("{:?}", asked(&mut ui)) };
    assert_eq!(reply.answers, [protocol::model::ProposalPart::Written { text: "Keep it in dispatch.".into() }]);
    assert_eq!(reply.note, "I can try it tomorrow.");
    ui.wait("the receipt", |ui| !ui.has("send-proposal-answer"));
    assert!(!ui.has("choose-0-0"));
}

/// Revises the proposal `id`: A kept, B dropped, and C added and recommended.
fn queue_revise(hub: &TestHub, id: ProposalId) {
    hub.queue_turn(move |mut turn| {
        let id = id.clone();
        async move {
            let call = turn.next_id("toolu");
            turn.event(mcp(&turn.next_id("msg"), &call, "roundhouse", "revise_proposal", json!({ "proposal": id })));
            let proposed = Proposed {
                title: "Holding a train".into(),
                context: "Trains wait a minute.".into(),
                questions: vec![ProposalQuestion {
                    header: "Holding".into(),
                    text: "Where does the wait live?".into(),
                    details: String::new(),
                    options: vec![
                        ProposalOption {
                            label: "The signal".into(),
                            description: String::new(),
                            body: String::new(),
                            letter: None,
                        },
                        ProposalOption {
                            label: "The board".into(),
                            description: String::new(),
                            body: String::new(),
                            letter: OptionLetter::read("C"),
                        },
                    ],
                    recommended: Some(Recommendation { option: OptionPlace(1), why: String::new() }),
                }],
            };
            let asked = Revise {
                id,
                proposed,
                changed: "Dropped B.".into(),
                call: Some(call.clone().into()),
                key: turn.next_id("ask").into(),
                images: Vec::new(),
                attachments: Vec::new(),
            };
            let record = turn.ask_hub(asked).await.expect("hub revises proposal");
            let msg = format!("Revised {} as revision {}.", record.proposal.id, record.proposal.current.number);
            turn.event(mcp_said(&call, &msg, false));
            turn.say("revised");
        }
    });
}

fn queue_withdraw(hub: &TestHub, id: ProposalId, why: &str) {
    let why = why.to_string();
    hub.queue_turn(move |mut turn| {
        let (id, why) = (id.clone(), why.clone());
        async move {
            let call = turn.next_id("toolu");
            let input = json!({ "proposal": id, "why": why });
            turn.event(mcp(&turn.next_id("msg"), &call, "roundhouse", "withdraw_proposal", input));
            let asked = Withdraw { id, why, call: Some(call.clone().into()) };
            let record = turn.ask_hub(asked).await.expect("hub withdraws proposal");
            turn.event(mcp_said(&call, &format!("Withdrew {}.", record.proposal.id), false));
            turn.say("withdrawn");
        }
    });
}

pub(crate) fn outline(part: u64) -> ElementId {
    ElementId::NamedInteger("proposal-outline".into(), part)
}

#[gpui_kit::test]
fn a_revision_gets_a_line_and_the_tab_shows_it(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    a_proposal(&hub, &mut ui);
    let chat = ui.active_chat();
    let id = ui.view().records().proposals(&chat)[0].id.clone();

    queue_revise(&hub, id.clone());
    ui.paste_text("revise");
    ui.press("enter");

    ui.wait_idle_with("the turn to finish", |text| text.contains("revised"));
    ui.wait("the revision's line", |ui| ui.has(SharedString::from(format!("revised/{id}/2"))));
    let replaced = "Proposed Holding a train: Revision 1 · replaced by revision 2";
    ui.wait("the first's line says the second replaced it", |ui| !ui.labelled(replaced).is_empty());
    ui.click(SharedString::from(format!("open-proposal/{id}/2")));
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    // What changed, the context, the question, its two options and the recommendation.
    ui.wait("a part for what changed, besides the rest", |ui| ui.has(outline(5)) && !ui.has(outline(6)));
    let view = ui.view();
    let question = &view.records().proposals(&chat)[0].current.proposed.questions[0];
    assert_eq!(question.letter(OptionPlace(1)).map(|letter| letter.to_string()).as_deref(), Some("C"));
}

/// Send is off while the tab shows the first revision, since the hub would refuse an answer to it.
#[gpui_kit::test]
fn a_revision_written_while_the_person_answers_waits_to_be_shown(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let open = a_proposal(&hub, &mut ui);
    let chat = ui.active_chat();
    let id = ui.view().records().proposals(&chat)[0].id.clone();
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    ui.click("choose-0-0");
    ui.click("proposal-note");
    ui.input("While the platform clears too.");
    ui.click("proposal-band-chat");
    ui.wait("the chat", |ui| showing(ui) == Showing::Chat);

    queue_revise(&hub, id);
    ui.click("composer");
    ui.paste_text("revise");
    ui.press("enter");
    ui.wait_idle_with("the turn to finish", |text| text.contains("revised"));
    ui.click("show-proposal-tab");

    ui.wait("the banner that says a newer revision is there", |ui| ui.has("proposal-revised-since"));
    assert!(ui.off("send-proposal-answer"), "the hub would refuse an answer to the first revision");
    assert!(!ui.has(outline(5)), "the first revision, which has no part for what changed");
    let view = ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.proposal_tab_view()).unwrap();
    assert_eq!(ui.cx.read_entity(&view, ProposalView::note_text), "While the platform clears too.");
    ui.click("show-newest-revision");
    ui.wait("the second revision, without the banner", |ui| ui.has(outline(5)) && !ui.has("proposal-revised-since"));
    assert_eq!(ui.cx.read_entity(&view, ProposalView::note_text), "While the platform clears too.");
    ui.click("send-proposal-answer");
    let answered = |ui: &mut Ui<'_>| ui.view().records().proposals(&chat)[0].current.clone();
    ui.wait("the answer's record", |ui| answered(ui).response.is_some());
    let second = answered(&mut ui);
    let Some(Response::Chose(choice)) = second.response else { panic!("{:?}", second.response) };
    assert_eq!(second.number, RevisionNumber(2));
    assert_eq!((choice.chosen, choice.note.as_str()), (vec![OptionPlace(0)], "While the platform clears too."));
}

#[gpui_kit::test]
fn a_withdrawn_proposal_says_why_and_takes_no_answer(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    a_proposal(&hub, &mut ui);
    let chat = ui.active_chat();
    let id = ui.view().records().proposals(&chat)[0].id.clone();

    queue_withdraw(&hub, id.clone(), "Dispatch decides where holds live now.");
    ui.paste_text("withdraw");
    ui.press("enter");

    ui.wait_idle_with("the turn to finish", |text| text.contains("withdrawn"));
    ui.wait("the withdrawal's line", |ui| ui.has(SharedString::from(format!("withdrew/{id}"))));
    let why = "Withdrew Holding a train: Dispatch decides where holds live now.";
    assert!(!ui.labelled(why).is_empty(), "it says why");
    let proposed = |ui: &mut Ui<'_>| ui.labelled("Proposed Holding a train: 2 options · withdrawn").is_empty();
    ui.wait("the proposal's line says it's withdrawn", |ui| !proposed(ui));
    ui.click(SharedString::from(format!("open-withdrawn/{id}")));
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    ui.wait("the banner that says why", |ui| ui.has("proposal-withdrawn"));
    assert!(!ui.has("choose-0-0") && !ui.has("proposal-answer"), "nothing to choose, and no answer bar");
}

#[gpui_kit::test]
fn a_link_in_the_note_edits_as_one_and_goes_with_the_answer_as_an_address(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let open = a_proposal(&hub, &mut ui);
    let chat = ui.active_chat();
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    ui.click("choose-0-0");
    ui.click("proposal-note");
    let view = ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.proposal_tab_view()).unwrap();
    let link = protocol::link::Link::Session(chat.clone()).to_string();
    ui.paste_text(&format!("See {link}"));
    ui.press("backspace");
    assert_eq!(ui.cx.read_entity(&view, ProposalView::note_text), "See ");
    ui.press("secondary-z");
    ui.press("enter");
    ui.wait("the answer with its whole link", |ui| {
        ui.view().records().proposals(&chat)[0]
            .current
            .choice()
            .is_some_and(|answer| answer.note == format!("See {link}"))
    });
}
