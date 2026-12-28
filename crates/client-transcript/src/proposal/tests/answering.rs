use gpui_kit::{Entity, TestAppContext};
use protocol::model::{OptionLetter, OptionPlace, Response, RevisionNumber};

use super::super::ProposalView;
use super::super::answering::Choosing;
use super::support::{Hub, answered, answers, responded, sent_anything, until_heard, view, view_on};

#[gpui_kit::test]
fn an_answer_sent_again_after_a_failure_is_the_same_request(cx: &mut TestAppContext) {
    let (view, asked) = view(cx);

    view.update(cx, |view, cx| {
        view.choose(0, Some(OptionPlace(1)), cx);
        view.send(cx);
    });
    until_heard(1, &view, &asked, cx);
    view.update(cx, ProposalView::send);
    until_heard(2, &view, &asked, cx);

    let asked = answers(&asked);
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].chosen, [OptionPlace(1)]);
    assert_eq!(asked[1], asked[0], "the same answer, by the same request");
}

#[gpui_kit::test]
fn an_answer_seen_after_a_failure_and_then_taken_back_is_a_new_request(cx: &mut TestAppContext) {
    let (view, asked) = view(cx);
    view.update(cx, |view, cx| {
        view.choose(0, Some(OptionPlace(1)), cx);
        view.send(cx);
    });
    until_heard(1, &view, &asked, cx);

    view.update(cx, |view, cx| {
        view.set_proposal(answered(), cx);
        view.set_proposal(protocol::fixtures::proposal("p").into(), cx);
        view.send(cx);
    });
    until_heard(2, &view, &asked, cx);
    let asked = answers(&asked);
    assert_eq!(asked[1].chosen, asked[0].chosen);
    assert_ne!(asked[1].client_request_id, asked[0].client_request_id);
}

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

#[gpui_kit::test]
fn nothing_is_sent_once_its_responded_to(cx: &mut TestAppContext) {
    for response in [answered(), responded(Response::Unknown)] {
        let (view, asked) = view(cx);

        view.update(cx, |view, cx| {
            view.choose(0, Some(OptionPlace(0)), cx);
            view.set_proposal(response, cx);
            view.send(cx);
        });

        assert!(!sent_anything(&view, cx));
        assert_eq!(asked.len(), 0);
    }
}

#[test]
fn a_response_only_a_newer_hub_knows_is_drawn_as_responded() {
    let newer = responded(Response::Unknown);

    let line = crate::rows::proposal_response_line(Some(&newer), RevisionNumber::FIRST);
    assert_eq!((line.verb, line.title.as_deref(), line.said.as_str()), ("answered", Some("Search"), "Responded"));
}

#[test]
fn another_round_is_drawn_as_a_reply_with_a_note() {
    let round = protocol::model::Round { note: "Could the board own it?".into(), at_ms: 0 };
    let asked = responded(Response::AnotherRound(round));

    let line = crate::rows::proposal_response_line(Some(&asked), RevisionNumber::FIRST);

    assert_eq!((line.verb, line.said.as_str()), ("replied to", "Another round, with a note"));
}

#[gpui_kit::test]
fn an_answer_is_unsent_while_anything_is_chosen_and_not_once_its_answered(cx: &mut TestAppContext) {
    let (view, _hub) = view(cx);

    let unsent = |view: &Entity<ProposalView>, cx: &mut TestAppContext| view.read_with(cx, ProposalView::has_unsent);
    assert!(!unsent(&view, cx));
    view.update(cx, |view, cx| view.choose(0, Some(OptionPlace(0)), cx));
    assert!(unsent(&view, cx));
    view.update(cx, |view, cx| view.set_proposal(answered(), cx));
    assert!(!unsent(&view, cx));
}

#[gpui_kit::test]
fn an_answer_on_its_way_isnt_sent_again(cx: &mut TestAppContext) {
    let (release, held) = flume::bounded(1);
    let (view, asked) = view_on(Hub::HoldsFirst(held), cx);

    view.update(cx, |view, cx| {
        view.choose(0, Some(OptionPlace(1)), cx);
        view.send(cx);
        view.send(cx);
    });

    waiting::thread::wait("the hub to hear the answer", || asked.len() > 0);
    // Every command started by `view.send` is counted before `view.update` returns, so waiting for all commands to
    // finish after releasing the first proves no second request was started.
    let finished = view.read_with(cx, |view, _| view.hub.commands().finished());
    assert!(finished.try_recv().is_err(), "the first answer is still in flight");
    release.send(()).unwrap();
    finished.recv_timeout(waiting::LIMIT).expect("all in-flight commands to finish");
    assert_eq!(asked.len(), 1);
}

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

#[test]
fn a_partial_answer_and_a_note_alone_have_different_lines_even_after_a_revision() {
    use protocol::model::{ProposalPart, ProposalResponse};
    let mut proposal = protocol::fixtures::proposal("p");
    let mut first = proposal.current.clone();
    let questions = &mut first.proposed.questions;
    questions.push(questions[0].clone());
    let mut second = first.clone();
    second.number = RevisionNumber(2);
    let reply = |answer| {
        Some(Response::Replied(ProposalResponse {
            by: None,
            answers: vec![answer, ProposalPart::Undecided],
            note: "For discussion.".to_owned(),
            at_ms: 0,
        }))
    };
    first.response = reply(ProposalPart::Written { text: "Shared file".to_owned() });
    second.response = reply(ProposalPart::Undecided);
    proposal.revisions = vec![first.summary(), second.summary()];
    proposal.current = second;

    let partial = crate::rows::proposal_response_line(Some(&proposal), RevisionNumber::FIRST);
    let note = crate::rows::proposal_response_line(Some(&proposal), RevisionNumber(2));
    assert_eq!((partial.verb, partial.said.as_str()), ("answered", "1 of 2 questions · with a note, in revision 1"));
    assert_eq!((note.verb, note.said.as_str()), ("replied to", "Note only, in revision 2"));
}
