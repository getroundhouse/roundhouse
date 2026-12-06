use std::sync::Arc;

use gpui_kit::TestAppContext;
use protocol::model::{
    OptionLetter, OptionPlace, Proposal, ProposalOption, ProposalRevision, Response, RevisionNumber, Round,
};

use super::super::ProposalView;
use super::super::bar::held_back_said;
use super::super::document::changed_heading;
use super::super::held::carried;
use super::support::{Hub, answered, answers, responded, sent_anything, until_heard, view, view_on, write_note};

/// The fixture's options are A, On the hub, and B, In each client.
fn revised(options: &[(&str, &str)]) -> Arc<Proposal> {
    let first = protocol::fixtures::proposal("p");
    let mut current = ProposalRevision { number: RevisionNumber(2), ..first.current.clone() };
    let option = |(label, letter): &(&str, &str)| ProposalOption {
        label: (*label).into(),
        description: String::new(),
        body: String::new(),
        letter: OptionLetter::read(letter),
    };
    current.proposed.questions[0].options = options.iter().map(option).collect();
    Arc::new(Proposal { current, ..first })
}

fn revised_as_it_was() -> Arc<Proposal> {
    revised(&[("On the hub", "A"), ("In each client", "B")])
}

#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "a-revision-of-the-proposal-that-the-agent-writes-while-you-re-answering-waits-until-you-show-it"
)]
#[gpui_kit::test]
fn a_revision_is_held_back_while_the_tab_is_in_sight_or_holds_something_unsent(cx: &mut TestAppContext) {
    for in_sight in [true, false] {
        let (view, _hub) = view(cx);

        view.update(cx, |view, cx| {
            view.set_in_sight(in_sight, cx);
            if !in_sight {
                view.choose(0, Some(OptionPlace(1)), cx);
            }
            view.set_proposal(revised_as_it_was(), cx);
            view.choose(0, Some(OptionPlace(1)), cx);
            view.send(cx);
        });

        let (shown, held) = view.read_with(cx, |view, _| (view.proposal().current.number, view.held_back()));
        assert_eq!((shown, held), (RevisionNumber::FIRST, Some(RevisionNumber(2))), "in sight: {in_sight}");
        assert!(!sent_anything(&view, cx), "nothing is sent to a revision the agent replaced");
        assert!(view.read_with(cx, ProposalView::has_unsent), "what's chosen is kept");
    }
    let (noted, _hub) = view(cx);
    write_note(&noted, "Hold it while the platform clears.", cx);
    noted.update(cx, |view, cx| {
        view.set_in_sight(false, cx);
        view.set_proposal(revised_as_it_was(), cx);
    });
    let held = noted.read_with(cx, |view, _| view.held_back());
    assert_eq!(held, Some(RevisionNumber(2)), "a note written and not sent holds it back too");
}

#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "when-you-aren-t-answering-a-newer-revision-of-the-proposal-takes-the-older-one-s-place-in-the-tab-at-once"
)]
#[spec_link::spec(
    "proposals/answering.md",
    "another-round-asks-the-agent-to-write-the-proposal-again-without-choosing"
)]
#[gpui_kit::test]
fn a_revision_takes_the_page_at_once_when_nothing_would_be_lost(cx: &mut TestAppContext) {
    let round = Response::AnotherRound(Round { note: "Could the board own it?".into(), at_ms: 0 });
    for (said, responded_to) in
        [("nothing", None), ("an answer", Some(answered())), ("another round", Some(responded(round)))]
    {
        let (view, _) = view(cx);

        view.update(cx, |view, cx| {
            if let Some(responded_to) = responded_to {
                view.set_in_sight(true, cx);
                view.choose(0, Some(OptionPlace(1)), cx);
                view.set_proposal(responded_to, cx);
            }
            view.set_proposal(revised_as_it_was(), cx);
        });

        let (shown, held) = view.read_with(cx, |view, _| (view.proposal().current.number, view.held_back()));
        assert_eq!((shown, held), (RevisionNumber(2), None), "after {said}");
        assert!(!view.read_with(cx, ProposalView::has_unsent), "what was chosen was sent, so it isn't chosen again");
    }
}

#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "the-banner-s-button-such-as-show-revision-2-shows-the-newer-revision-from-its-top-and-so-does-the-open-button-on-a-line-of-the-proposal-in-the-chat"
)]
#[gpui_kit::test]
fn showing_the_newest_keeps_what_was_chosen_under_its_letter(cx: &mut TestAppContext) {
    let (view, asked) = view(cx);

    view.update(cx, |view, cx| {
        view.choose(0, Some(OptionPlace(1)), cx);
        view.set_proposal(revised(&[("In each client", "B"), ("On the hub", "A")]), cx);
        view.show_newest(cx);
        view.send(cx);
    });
    until_heard(1, &view, &asked, cx);

    let asked = answers(&asked);
    assert_eq!(asked.len(), 1);
    assert_eq!((asked[0].revision, asked[0].chosen.as_slice()), (RevisionNumber(2), &[OptionPlace(0)][..]));
    assert_eq!(view.read_with(cx, |view, _| view.held_back()), None);
}

#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "the-banner-s-button-such-as-show-revision-2-shows-the-newer-revision-from-its-top-and-so-does-the-open-button-on-a-line-of-the-proposal-in-the-chat"
)]
#[test]
fn what_was_chosen_goes_on_only_to_the_same_question_and_letter() {
    let first = protocol::fixtures::proposal("p").current.proposed;
    let chose_b = [Some(OptionPlace(1))];
    let second = |options: &[(&str, &str)]| revised(options).current.proposed.clone();
    let mut renamed = second(&[("On the hub", "A"), ("In each client", "B")]);
    renamed.questions[0].header = "Storage".into();
    let mut after_another = second(&[("On the hub", "A"), ("In each client", "B")]);
    after_another.questions.insert(0, renamed.questions[0].clone());

    let moved = carried(&chose_b, &first, &second(&[("In each client", "B"), ("On the hub", "A")]));
    let dropped = carried(&chose_b, &first, &second(&[("On the hub", "A"), ("In a file", "C")]));

    assert_eq!(moved, [Some(OptionPlace(0))], "B is first now");
    assert_eq!(dropped, [None], "B is gone");
    assert_eq!(carried(&chose_b, &first, &renamed), [None], "the question is another");
    assert_eq!(carried(&chose_b, &first, &after_another), [None, None], "the question has moved");
    assert_eq!(carried(&[], &first, &first), [None], "nothing was chosen");
}

#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "a-revision-of-the-proposal-that-the-agent-writes-while-you-re-answering-waits-until-you-show-it"
)]
#[gpui_kit::test]
fn an_answer_kept_before_the_agent_revised_isnt_carried_on(cx: &mut TestAppContext) {
    let (view, asked) = view_on(Hub::Keeps, cx);

    view.update(cx, |view, cx| {
        view.set_in_sight(true, cx);
        view.choose(0, Some(OptionPlace(1)), cx);
        view.send(cx);
        view.set_proposal(revised_as_it_was(), cx);
        view.show_newest(cx);
    });
    let while_sending = view.read_with(cx, |view, _| view.proposal().current.number);
    until_heard(1, &view, &asked, cx);

    assert_eq!(while_sending, RevisionNumber::FIRST, "the page stays until the hub says whether it kept the answer");
    assert_eq!(asked.len(), 1);
    assert_eq!(view.read_with(cx, |view, _| view.proposal().current.number), RevisionNumber(2));
    assert!(!view.read_with(cx, ProposalView::has_unsent));
}

#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "the-tab-shows-the-proposal-s-newest-revision-which-starts-with-what-changed-since-the-one-before"
)]
#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "a-revision-of-the-proposal-that-the-agent-writes-while-you-re-answering-waits-until-you-show-it"
)]
#[test]
fn the_page_names_the_revision_before_and_the_banner_the_newer_one() {
    assert_eq!(changed_heading(RevisionNumber(2)), "What changed since revision 1");
    assert_eq!(held_back_said(RevisionNumber(3)), "The agent wrote revision 3, so this one can't be answered.");
}
