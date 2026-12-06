use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{AppContext as _, Entity, TestAppContext};
use protocol::model::{
    Choice, OptionLetter, OptionPlace, Proposal, ProposalQuestion, ProposalRevision, Response, RevisionNumber, Round,
    Withdrawal,
};

use super::super::ProposalView;
use super::super::answering::{Choosing, Sending};
use super::super::bar::{answered as answered_said, banner_said, picked, round_said};
use super::support::{
    Hub, answered, answers, failure, responded, rounds, sent_anything, stand_in, until_heard, view, view_on, write_note,
};

#[spec_link::spec(
    "proposals/answering.md",
    "if-the-hub-couldn-t-save-your-answer-or-your-request-for-another-round-the-bar-says-why-and-the-same-button-sends-it-again"
)]
#[gpui_kit::test]
fn an_answer_sent_again_after_a_failure_is_the_same_request(cx: &mut TestAppContext) {
    let (view, asked) = view(cx);

    view.update(cx, |view, cx| {
        view.choose(0, Some(OptionPlace(1)), cx);
        view.send(cx);
    });
    until_heard(1, &view, &asked, cx);
    let failed = view.read_with(cx, |view, _| match &view.answering.sending {
        Sending::Failed(why) => why.clone(),
        Sending::Idle | Sending::Going => String::new(),
    });
    view.update(cx, ProposalView::send);
    until_heard(2, &view, &asked, cx);

    assert!(failed.contains("the hub went away"), "the bar says why: {failed:?}");
    let asked = answers(&asked);
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].chosen, [OptionPlace(1)]);
    assert_eq!(asked[1], asked[0], "the same answer, by the same request");
}

#[spec_link::spec(
    "proposals/answering.md",
    "if-the-hub-couldn-t-save-your-answer-or-your-request-for-another-round-the-bar-says-why-and-the-same-button-sends-it-again"
)]
#[gpui_kit::test]
fn an_answer_changed_after_a_failure_is_a_new_request(cx: &mut TestAppContext) {
    let (view, asked) = view(cx);

    view.update(cx, |view, cx| {
        view.choose(0, Some(OptionPlace(1)), cx);
        view.send(cx);
    });
    until_heard(1, &view, &asked, cx);
    view.update(cx, |view, cx| {
        view.choose(0, Some(OptionPlace(0)), cx);
        view.send(cx);
    });
    until_heard(2, &view, &asked, cx);

    let asked = answers(&asked);
    assert_eq!(asked[1].chosen, [OptionPlace(0)]);
    assert_ne!(asked[1].client_request_id, asked[0].client_request_id);
}

#[spec_link::spec(
    "proposals/answering.md",
    "once-you-ve-answered-the-bar-says-what-you-chose-with-your-note-and-only-the-option-you-chose-keeps-its-button-as-chosen"
)]
#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "a-withdrawn-proposal-s-tab-says-why-in-a-banner-across-the-top-of-its-page-and-you-can-t-answer-it-or-ask-for-another-round"
)]
#[gpui_kit::test]
fn nothing_is_sent_once_its_responded_to_or_withdrawn(cx: &mut TestAppContext) {
    let withdrawal = Withdrawal { why: "Dispatch decides now.".into(), call: None, at_ms: 0 };
    let withdrawn = Arc::new(Proposal { withdrawn: Some(withdrawal), ..protocol::fixtures::proposal("p") });
    for response in [answered(), responded(Response::Unknown), withdrawn] {
        let (view, asked) = view(cx);

        view.update(cx, |view, cx| {
            view.choose(0, Some(OptionPlace(0)), cx);
            view.set_proposal(response, cx);
            view.send(cx);
        });

        assert!(!sent_anything(&view, cx));
        assert_eq!(asked.len(), 0);
        assert!(!view.read_with(cx, ProposalView::has_unsent), "nothing keeps another proposal out of the tab");
    }
}

#[test]
fn a_response_only_a_newer_hub_knows_is_drawn_as_responded() {
    let newer = responded(Response::Unknown);

    let line = crate::proposal_response_line(Some(&newer), RevisionNumber::FIRST);
    assert_eq!((line.verb, line.title.as_deref(), line.said.as_str()), ("Answered", Some("Search"), "Responded"));
}

#[spec_link::spec(
    "proposals/in-the-chat.md",
    "when-you-ask-for-another-round-your-request-shows-as-a-line-like-an-answer-s-which-says-replied-and-another-round-with-a-note"
)]
#[test]
fn another_round_is_drawn_as_a_reply_with_a_note() {
    let round = protocol::model::Round { note: "Could the board own it?".into(), at_ms: 0 };
    let asked = responded(Response::AnotherRound(round));

    let line = crate::proposal_response_line(Some(&asked), RevisionNumber::FIRST);

    assert_eq!((line.verb, line.said.as_str()), ("Replied", "Another round, with a note"));
}

#[spec_link::spec("proposals/answering.md", "what-you-choose-and-write-isn-t-saved-before-you-send-it")]
#[gpui_kit::test]
fn an_answer_is_unsent_while_anything_is_chosen_and_not_once_its_answered(cx: &mut TestAppContext) {
    let (view, _hub) = view(cx);

    let unsent = |view: &Entity<ProposalView>, cx: &mut TestAppContext| view.read_with(cx, ProposalView::has_unsent);
    assert!(!unsent(&view, cx));
    view.update(cx, |view, cx| view.choose(0, Some(OptionPlace(0)), cx));
    assert!(unsent(&view, cx));
    view.update(cx, |view, cx| view.set_proposal(answered(), cx));
    assert!(!unsent(&view, cx));
    let (noted, _hub) = super::support::view(cx);
    write_note(&noted, "Could the board own it?", cx);
    assert!(unsent(&noted, cx), "a note with nothing chosen is unsent too");
}

#[spec_link::spec(
    "proposals/answering.md",
    "if-the-hub-couldn-t-save-your-answer-or-your-request-for-another-round-the-bar-says-why-and-the-same-button-sends-it-again"
)]
#[gpui_kit::test]
fn an_answer_on_its_way_isnt_sent_again(cx: &mut TestAppContext) {
    let (view, asked) = view_on(Hub::Waits, cx);

    view.update(cx, |view, cx| {
        view.choose(0, Some(OptionPlace(1)), cx);
        view.send(cx);
        view.send(cx);
    });

    waiting::thread::until(Duration::from_secs(10), "the hub to hear the answer", || asked.len() > 0);
    // The client sends requests side by side, so a second would reach the hub while the first waits.
    waiting::thread::for_what_mustnt_happen(Duration::from_millis(200));
    assert_eq!(asked.len(), 1);
}

#[spec_link::spec(
    "proposals/answering.md",
    "once-you-ve-answered-the-bar-says-what-you-chose-with-your-note-and-only-the-option-you-chose-keeps-its-button-as-chosen"
)]
#[spec_link::spec(
    "proposals/answering.md",
    "another-round-asks-the-agent-to-write-the-proposal-again-without-choosing"
)]
#[gpui_kit::test]
fn a_response_other_than_a_choice_leaves_nothing_to_choose(cx: &mut TestAppContext) {
    let (view, _hub) = view(cx);
    let round = protocol::model::Round { note: "Could the board own it?".into(), at_ms: 0 };
    let (asked, newer) = (responded(Response::AnotherRound(round)), responded(Response::Unknown));
    let waiting = protocol::fixtures::proposal("p");

    let buttons = cx.update(|_| {
        [waiting.current.standing(), asked.current.standing(), newer.current.standing()].map(|standing| {
            let choosing = Choosing { this: view.downgrade(), chosen: &[], standing };
            choosing.button(0, OptionPlace(0), OptionLetter::read("A").unwrap()).is_some()
        })
    });

    assert_eq!(buttons, [true, false, false], "Choose while it waits, and nothing once it's responded to");
}

#[spec_link::spec(
    "proposals/answering.md",
    "a-bar-at-the-foot-of-the-tab-has-a-box-for-a-note-to-the-agent-what-you-ve-chosen-for-each-question-another-round-and-send"
)]
#[test]
fn the_bar_says_whats_picked_for_each_question_by_its_header_when_there_are_several() {
    let question = protocol::fixtures::proposal("p").current.proposed.questions[0].clone();

    let said = [(None, false), (Some(OptionPlace(1)), false), (Some(OptionPlace(0)), true), (None, true)]
        .map(|(chosen, several)| picked(&question, chosen, several));

    assert_eq!(said, ["Not chosen", "B · In each client", "Index: A · On the hub", "Index: Not chosen"]);
}

#[spec_link::spec(
    "proposals/answering.md",
    "once-you-ve-answered-the-bar-says-what-you-chose-with-your-note-and-only-the-option-you-chose-keeps-its-button-as-chosen"
)]
#[test]
fn once_answered_the_bar_says_what_was_chosen_then_the_note() {
    let choice = |note: &str| Choice { chosen: vec![OptionPlace(1)], note: note.into(), at_ms: 0 };
    let answer = |note: &str| {
        let revision = protocol::fixtures::proposal("p").current;
        answered_said(&ProposalRevision { response: Some(Response::Chose(choice(note))), ..revision }, &choice(note))
    };

    assert_eq!(answer(""), ("Chose B, In each client".to_string(), None));
    assert_eq!(answer("Keep it small."), ("Chose B, In each client".to_string(), Some("Keep it small.".to_string())));
}

#[spec_link::spec(
    "proposals/answering.md",
    "another-round-asks-the-agent-to-write-the-proposal-again-without-choosing"
)]
#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "a-withdrawn-proposal-s-tab-says-why-in-a-banner-across-the-top-of-its-page-and-you-can-t-answer-it-or-ask-for-another-round"
)]
#[test]
fn a_banner_says_another_round_was_asked_for_or_why_the_agent_withdrew() {
    let asked = responded(Response::AnotherRound(Round { note: "Could the board own it?".into(), at_ms: 0 }));
    let withdrawal = Withdrawal { why: " Dispatch decides now. ".into(), call: None, at_ms: 0 };
    let withdrawn = Proposal { withdrawn: Some(withdrawal), ..protocol::fixtures::proposal("p") };

    let said = [&*asked, &withdrawn, &protocol::fixtures::proposal("p")].map(banner_said);

    let round = "You asked for another round. Revision 2 shows here once the agent writes it.";
    assert_eq!(said[0], Some(("proposal-another-round", round.to_string())));
    assert_eq!(said[1], Some(("proposal-withdrawn", "Withdrawn by the agent: Dispatch decides now.".to_string())));
    assert_eq!(said[2], None, "none while it waits");
}

#[spec_link::spec(
    "proposals/answering.md",
    "if-the-hub-couldn-t-save-your-answer-or-your-request-for-another-round-the-bar-says-why-and-the-same-button-sends-it-again"
)]
#[gpui_kit::test]
fn another_round_sent_again_after_a_failure_says_why_and_is_the_same_request(cx: &mut TestAppContext) {
    let (view, asked) = view(cx);
    write_note(&view, "Could the board own it?", cx);

    view.update(cx, ProposalView::another_round);
    until_heard(1, &view, &asked, cx);
    let failed = failure(&view, cx);
    view.update(cx, ProposalView::another_round);
    until_heard(2, &view, &asked, cx);

    assert_eq!(failed, "Couldn't ask for another round: the hub went away", "the bar says why");
    let rounds = rounds(&asked);
    assert_eq!(rounds.len(), 2);
    assert_eq!(rounds[0].note, "Could the board own it?");
    assert_eq!(rounds[1], rounds[0], "the same request");
}

#[spec_link::spec(
    "proposals/answering.md",
    "another-round-asks-the-agent-to-write-the-proposal-again-without-choosing"
)]
#[test]
fn once_another_round_is_asked_for_the_bar_says_so_then_the_note() {
    let round = Round { note: "Could the board own it?".into(), at_ms: 0 };

    assert_eq!(round_said(&round), ("Another round", "Could the board own it?".to_string()));
}

#[spec_link::spec(
    "proposals/answering.md",
    "a-bar-at-the-foot-of-the-tab-has-a-box-for-a-note-to-the-agent-what-you-ve-chosen-for-each-question-another-round-and-send"
)]
#[gpui_kit::test]
fn an_answer_is_sent_only_once_each_question_has_an_option(cx: &mut TestAppContext) {
    let mut proposal = protocol::fixtures::proposal("p");
    let holding = proposal.current.proposed.questions[0].clone();
    proposal.current.proposed.questions.push(ProposalQuestion { header: "Clearing".into(), ..holding });
    let (hub, asked) = stand_in(Hub::Refuses, cx);
    let view = cx.update(|cx| cx.new(|cx| ProposalView::new(Arc::new(proposal), hub, cx)));

    view.update(cx, |view, cx| {
        view.choose(0, Some(OptionPlace(1)), cx);
        view.send(cx);
    });
    let sent_with_one = sent_anything(&view, cx);
    view.update(cx, |view, cx| {
        view.choose(1, Some(OptionPlace(0)), cx);
        view.send(cx);
    });
    until_heard(1, &view, &asked, cx);

    assert!(!sent_with_one, "not with the second question unanswered");
    assert_eq!(answers(&asked)[0].chosen, [OptionPlace(1), OptionPlace(0)]);
}
