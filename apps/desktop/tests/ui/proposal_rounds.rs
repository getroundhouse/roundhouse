#![cfg(test)]

use desktop::workspace_pane::Showing;
use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext};
use protocol::model::{OptionPlace, ProposalId, Response, RevisionNumber};
use transcript::ProposalView;

use crate::proposals::a_proposal;
use crate::subagents::showing;
use crate::support::{Stack, Ui};
use crate::tools::in_a_new_workspace;

#[spec_link::spec(
    "proposals/answering.md",
    "another-round-asks-the-agent-to-write-the-proposal-again-without-choosing"
)]
#[spec_link::spec(
    "proposals/in-the-chat.md",
    "when-you-ask-for-another-round-your-request-shows-as-a-line-like-an-answer-s-which-says-replied-and-another-round-with-a-note"
)]
#[gpui_kit::test]
fn another_round_is_asked_for_with_a_note_and_drawn_in_the_chat_as_a_reply(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);
    let open = a_proposal(&mut ui);
    let chat = ui.active_chat();
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    assert!(ui.off("another-round"), "nothing's written yet");

    ui.click("proposal-note");
    ui.input("Could the board own it?");
    ui.wait("Another round, once the note says something", |ui| !ui.off("another-round"));
    ui.click("another-round");

    let asked = |ui: &mut Ui<'_>| ui.view().records().proposals(&chat)[0].current.response.clone();
    ui.wait("the request's record", |ui| asked(ui).is_some());
    let Some(Response::AnotherRound(round)) = asked(&mut ui) else { panic!("{:?}", asked(&mut ui)) };
    assert_eq!(round.note, "Could the board own it?");
    ui.wait("the banner that says the next revision comes there", |ui| ui.has("proposal-another-round"));
    assert!(!ui.has("choose-0-0"), "nothing to choose once another round is asked for");
    ui.click("proposal-band-chat");
    ui.wait("the chat", |ui| showing(ui) == Showing::Chat);
    let replied = "Replied Holding a train: Another round, with a note";
    ui.wait("the reply's line", |ui| !ui.labelled(replied).is_empty());
    ui.wait("its mark in the outline", |ui| !ui.labelled("Replied Holding a train").is_empty());
}

/// What has the fake agent revise the proposal `id`: A kept, B dropped, and C added and recommended.
fn revise(id: &ProposalId) -> String {
    format!(
        r#"mcp:revise_proposal {{"proposal":"{id}","changed":"Dropped B.","title":"Holding a train","context":"Trains wait a minute.","questions":[{{"header":"Holding","question":"Where does the wait live?","options":[{{"label":"The signal"}},{{"label":"The board","letter":"C"}}],"recommended":"C"}}]}}"#
    )
}

fn outline(part: u64) -> ElementId {
    ElementId::NamedInteger("proposal-outline".into(), part)
}

#[spec_link::spec(
    "proposals/in-the-chat.md",
    "each-revision-of-a-proposal-has-a-line-where-the-call-that-wrote-it-is-in-the-chat-which-says-revised"
)]
#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "the-tab-shows-the-proposal-s-newest-revision-which-starts-with-what-changed-since-the-one-before"
)]
#[spec_link::spec(
    "proposals.md",
    "the-agent-gives-each-option-its-letter-from-a-on-so-the-letters-can-skip-one-as-a-c-d"
)]
#[gpui_kit::test]
fn a_revision_gets_a_line_and_the_tab_shows_it(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);
    a_proposal(&mut ui);
    let chat = ui.active_chat();
    let id = ui.view().records().proposals(&chat)[0].id.clone();

    ui.paste_text(&format!("{}; say:revised", revise(&id)));
    ui.press("enter");

    ui.wait_idle_with("the turn to finish", |text| text.contains("revised"));
    ui.wait("the revision's line", |ui| ui.has(SharedString::from(format!("revised/{id}/2"))));
    let revised = "Revised Holding a train: Revision 2 · 2 options · waiting for you";
    assert_eq!(ui.labelled(revised).len(), 1, "the line says Revised, which revision, and that it waits");
    let replaced = "Proposed Holding a train: Revision 1 · replaced by revision 2";
    ui.wait("the first's line says the second replaced it", |ui| !ui.labelled(replaced).is_empty());
    ui.click(SharedString::from(format!("open-proposal/{id}/2")));
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    // What changed, the context, the question, its two options and the recommendation.
    ui.wait("a part for what changed, besides the rest", |ui| ui.has(outline(5)) && !ui.has(outline(6)));
    let page = ui.texts_shown();
    let (changed, context) = (page.find("Dropped B."), page.find("Trains wait a minute."));
    assert!(changed.is_some() && changed < context, "what changed, before the context: {page}");
    let view = ui.view();
    let question = &view.records().proposals(&chat)[0].current.proposed.questions[0];
    assert_eq!(question.letter(OptionPlace(1)).map(|letter| letter.to_string()).as_deref(), Some("C"));
}

/// Send is off while the tab shows the first revision, since the hub would refuse an answer to it.
#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "a-revision-of-the-proposal-that-the-agent-writes-while-you-re-answering-waits-until-you-show-it"
)]
#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "the-banner-s-button-such-as-show-revision-2-shows-the-newer-revision-from-its-top-and-so-does-the-open-button-on-a-line-of-the-proposal-in-the-chat"
)]
#[spec_link::spec(
    "proposals/answering.md",
    "once-you-ve-answered-the-bar-says-what-you-chose-with-your-note-and-only-the-option-you-chose-keeps-its-button-as-chosen"
)]
#[gpui_kit::test]
fn a_revision_written_while_the_person_answers_waits_to_be_shown(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);
    let open = a_proposal(&mut ui);
    let chat = ui.active_chat();
    let id = ui.view().records().proposals(&chat)[0].id.clone();
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    ui.click("choose-0-0");
    ui.click("proposal-note");
    ui.input("While the platform clears too.");
    ui.click("proposal-band-chat");
    ui.wait("the chat", |ui| showing(ui) == Showing::Chat);

    ui.click("composer");
    ui.paste_text(&format!("{}; say:revised", revise(&id)));
    ui.press("enter");
    ui.wait_idle_with("the turn to finish", |text| text.contains("revised"));
    ui.click("show-proposal-tab");

    ui.wait("the banner that says a newer revision is there", |ui| ui.has("proposal-revised-since"));
    assert!(ui.off("send-proposal-answer"), "the hub would refuse an answer to the first revision");
    assert!(ui.off("another-round"), "nor another round, though the note says something");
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
    ui.wait("only what was chosen keeps its button", |ui| ui.label("choose-0-0").as_deref() == Some("Chosen"));
}

#[spec_link::spec(
    "proposals/in-the-chat.md",
    "when-the-agent-withdraws-a-proposal-the-call-that-withdrew-it-has-a-line-that-says-withdrew-the-proposal-s-title-and-why"
)]
#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "a-withdrawn-proposal-s-tab-says-why-in-a-banner-across-the-top-of-its-page-and-you-can-t-answer-it-or-ask-for-another-round"
)]
#[gpui_kit::test]
fn a_withdrawn_proposal_says_why_and_takes_no_answer(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);
    a_proposal(&mut ui);
    let chat = ui.active_chat();
    let id = ui.view().records().proposals(&chat)[0].id.clone();
    let withdraw =
        format!(r#"mcp:withdraw_proposal {{"proposal":"{id}","why":"Dispatch decides where holds live now."}}"#);

    ui.paste_text(&format!("{withdraw}; say:withdrawn"));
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
