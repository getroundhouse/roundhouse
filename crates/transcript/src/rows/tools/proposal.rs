//! The line is drawn from the proposal's record, which names the call that wrote each revision, and doesn't open, since
//! what the agent wrote is read in the tab. A call whose proposal hasn't come, or which the hub refused, is drawn as
//! any other tool's.
//!
//! The prompt the hub sent the agent to say what was chosen is drawn as a line like it, where the agent took it, rather
//! than as something the person said, since they answered in the tab.

use client_core::calls::count;
use client_core::session_log::PromptState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _,
    TestSupportExt as _, div,
};
use look::Typeset as _;
use protocol::model::{
    Proposal, ProposalId, ResponseSummary, RevisionNumber, RevisionStanding, RevisionSummary, Seq, chosen_in_words,
};

use super::super::around::Answers;
use super::super::{Shared, row};
use super::Toggle;
use super::line::{Line, Part};
use crate::transcript::{Did, ProposalCall};
use crate::{PROPOSAL_ICON, TranscriptEvent};

/// It doesn't open, and has Open at its end.
pub(super) fn draw(call: &ProposalCall, toggle: &Toggle, cx: &App) -> AnyElement {
    let ProposalCall { proposal, did } = call;
    let title = proposal.current.proposed.title.trim().to_string();
    // Each line is its own element, the first revision's as it was before there were revisions.
    let (verb, said, id, button) = match *did {
        Did::Wrote(revision) => {
            let verb = if revision == RevisionNumber::FIRST { "Proposed" } else { "Revised" };
            let id = match revision.0 {
                1 => format!("proposed/{}", proposal.id),
                number => format!("revised/{}/{number}", proposal.id),
            };
            (verb, standing(proposal, revision), id, opens(&proposal.id, revision))
        }
        Did::Withdrew => {
            let why = proposal.withdrawn.as_ref().map(|withdrawal| withdrawal.why.trim().to_string());
            let button = ElementId::Name(format!("open-withdrawn/{}", proposal.id).into());
            ("Withdrew", why.unwrap_or_default(), format!("withdrew/{}", proposal.id), button)
        }
    };
    let label = format!("{verb} {title}: {said}");
    let line = Line::new(PROPOSAL_ICON, verb)
        .copies(title.clone())
        .part(Part::Chip(look::chip(look::ChipKind::Proposal, look::ChipSize::Regular, title)))
        .part(Part::Note(said.into()))
        .action(open(&proposal.id, button, toggle.shared));
    // It doesn't open, since what the agent wrote is read in the tab, which Open brings up. A call that failed made no
    // proposal, so there's nothing under it to say either.
    line.still(ElementId::Name(id.into()), label, &toggle.shared.line_text, cx)
}

const NEVER_GOT: &str = "The agent stopped before it read this, so it never got your answer. Ask it to read the \
    proposal, which keeps it.";

/// Faint until the agent has it, in `state`, and saying so when it never got it.
pub(in super::super) fn answered(
    seq: Seq,
    answers: &Answers,
    state: PromptState,
    shared: &Shared,
    cx: &App,
) -> AnyElement {
    let ResponseLine { verb, title, said } = response_line(answers.proposal.as_deref(), answers.revision);
    let label = match &title {
        Some(title) => format!("{verb} {title}: {said}"),
        None => format!("{verb} {said}"),
    };
    let chip = title.map(|title| Part::Chip(look::chip(look::ChipKind::Proposal, look::ChipSize::Regular, title)));
    let line = Line::new(PROPOSAL_ICON, verb).part(chip).part(Part::Note(said.into()));
    // Its own ID, since the proposal's line has one too.
    let line = line.action(open(&answers.id, ElementId::Name(format!("open-response/{seq}").into()), shared));
    let id = ElementId::Name(format!("answered-proposal/{seq}").into());
    let line =
        div().when(state != PromptState::Taken, |d| d.opacity(0.6)).child(line.still(id, label, &shared.line_text, cx));
    let never_got = (state == PromptState::Dropped).then(|| {
        div()
            .id(ElementId::Name(format!("answer-never-got/{seq}").into()))
            .typeset(look::Type::Detail)
            .text_color(look::colors(cx).text_faint)
            .child(NEVER_GOT)
            .test_support()
    });
    // On its own row, spaced as a row of calls is, so it reads as one of them.
    row().pb(look::Space::Small).child(line).children(never_got).into_any_element()
}

/// The newest says the agent withdrew it, as the tab does, if it did. Otherwise a revision says what was said to it, or
/// else the newest what it asks and that it waits, and an earlier one that the next replaced it before they answered.
fn standing(proposal: &Proposal, revision: RevisionNumber) -> String {
    let newest = revision == proposal.current.number;
    let withdrawn = newest && matches!(proposal.standing(), RevisionStanding::Withdrawn(_));
    let said = match responded(proposal, revision) {
        _ if withdrawn => format!("{} · withdrawn", asks(proposal)),
        Some(said) => said,
        None if newest => format!("{} · waiting for you", asks(proposal)),
        None => format!("replaced by revision {}", revision.next()),
    };
    if proposal.revised() { format!("Revision {revision} · {said}") } else { said }
}

/// A response to a proposal, as the chat's line says it and the queue above the composer does while the prompt that
/// tells the agent waits there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResponseLine {
    pub verb: &'static str,
    pub title: Option<String>,
    /// What the response was, in which revision once there are several, or only that it answers a proposal, until its
    /// record has come.
    pub said: String,
}

pub fn response_line(proposal: Option<&Proposal>, revision: RevisionNumber) -> ResponseLine {
    let Some(proposal) = proposal else {
        return ResponseLine { verb: "Answered", title: None, said: "a proposal".to_string() };
    };
    let summary = summary(proposal, revision);
    let replied = matches!(summary.and_then(|summary| summary.response), Some(ResponseSummary::AnotherRound { .. }));
    let said = responded(proposal, revision).unwrap_or_default();
    let said = if proposal.revised() { format!("{said}, in revision {revision}") } else { said };
    let verb = if replied { "Replied" } else { "Answered" };
    ResponseLine { verb, title: Some(proposal.current.proposed.title.trim().to_string()), said }
}

/// What was chosen, and whether a note went with it, or that they asked for another round.
fn responded(proposal: &Proposal, revision: RevisionNumber) -> Option<String> {
    Some(match summary(proposal, revision)?.response? {
        ResponseSummary::Chose { chosen, note, .. } => {
            let chosen = format!("Chose {}", chosen_in_words(&chosen));
            if note.is_empty() { chosen } else { format!("{chosen} · with a note") }
        }
        ResponseSummary::AnotherRound { .. } => "Another round, with a note".to_string(),
        ResponseSummary::Unknown => "Responded".to_string(),
    })
}

/// The newest from the record in full, and an earlier one from its summary.
fn summary(proposal: &Proposal, revision: RevisionNumber) -> Option<RevisionSummary> {
    if revision == proposal.current.number {
        Some(proposal.current.summary())
    } else {
        proposal.revision(revision).cloned()
    }
}

/// How many options, for one question, or how many questions.
fn asks(proposal: &Proposal) -> String {
    match proposal.current.proposed.questions.as_slice() {
        [one] => count(one.options.len(), "option", "options"),
        questions => count(questions.len(), "question", "questions"),
    }
}

/// The ID of the button that opens the proposal, by the revision too on a revision after the first, since its proposal
/// has a line for each.
fn opens(proposal: &ProposalId, revision: RevisionNumber) -> ElementId {
    let button = match revision {
        RevisionNumber::FIRST => format!("open-proposal/{proposal}"),
        revision => format!("open-proposal/{proposal}/{revision}"),
    };
    ElementId::Name(button.into())
}

/// Outlined, as a subagent's is.
fn open(proposal: &ProposalId, button: ElementId, shared: &Shared) -> AnyElement {
    let (this, id) = (shared.this.clone(), proposal.clone());
    look::button(button, look::ButtonKind::Outlined, look::ControlSize::Small, "Open")
        .icon(gpui_kit::assets::IconName::ArrowUpRight)
        .tooltip("Open in the proposal tab")
        .on_click(move |_, _, cx| {
            // The line under it would take the click too.
            cx.stop_propagation();
            let proposal = id.clone();
            let _ = this.update(cx, |_, cx| cx.emit(TranscriptEvent::OpenProposal { proposal }));
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use protocol::model::{Choice, OptionPlace, Proposal, Response, RevisionNumber, Round, Withdrawal};

    /// Withdrawn after the person asked for another round, as the agent may when the round shows it isn't needed: the
    /// proposal's line says withdrawn, as its tab does, rather than what was said to it.
    #[spec_link::spec(
        "proposals/in-the-chat.md",
        "when-the-agent-withdraws-a-proposal-the-call-that-withdrew-it-has-a-line-that-says-withdrew-the-proposal-s-title-and-why"
    )]
    #[spec_link::spec(
        "proposals/in-the-chat.md",
        "when-you-ask-for-another-round-your-request-shows-as-a-line-like-an-answer-s-which-says-replied-and-another-round-with-a-note"
    )]
    #[test]
    fn a_line_says_withdrawn_whatever_was_said_to_the_newest() {
        let mut proposal = protocol::fixtures::proposal("p");
        proposal.current.response = Some(Response::AnotherRound(Round { note: "Smaller".into(), at_ms: 0 }));
        proposal.revisions = vec![proposal.current.summary()];
        let asked = proposal.clone();
        let withdrawn =
            Proposal { withdrawn: Some(Withdrawal { why: "Decided".into(), call: None, at_ms: 0 }), ..proposal };

        let said = [&asked, &withdrawn].map(|proposal| super::standing(proposal, RevisionNumber::FIRST));

        assert_eq!(said, ["Another round, with a note", "2 options · withdrawn"]);
    }

    fn chose(proposal: &mut Proposal, option: u8, note: &str) {
        let choice = Choice { chosen: vec![OptionPlace(option)], note: note.into(), at_ms: 0 };
        proposal.current.response = Some(Response::Chose(choice));
        proposal.revisions = vec![proposal.current.summary()];
    }

    #[spec_link::spec(
        "proposals/in-the-chat.md",
        "the-call-that-made-a-proposal-has-a-line-that-says-proposed-the-proposal-s-title-how-many-options-it-has-and-that-it-s-waiting-for-you"
    )]
    #[test]
    fn a_proposals_line_says_what_it_asks_and_that_it_waits_until_its_answered() {
        let waiting = protocol::fixtures::proposal("p");
        let mut two_questions = waiting.clone();
        let question = two_questions.current.proposed.questions[0].clone();
        two_questions.current.proposed.questions.push(question);
        let (mut answered, mut noted) = (waiting.clone(), waiting.clone());
        chose(&mut answered, 1, "");
        chose(&mut noted, 1, "Keep it small.");

        let said = [&waiting, &two_questions, &answered, &noted]
            .map(|proposal| super::standing(proposal, RevisionNumber::FIRST));

        assert_eq!(
            said,
            [
                "2 options · waiting for you",
                "2 questions · waiting for you",
                "Chose B, In each client",
                "Chose B, In each client · with a note",
            ]
        );
    }

    /// The first revision answered nothing before the second replaced it, and the second was answered.
    #[spec_link::spec(
        "proposals/in-the-chat.md",
        "each-revision-of-a-proposal-has-a-line-where-the-call-that-wrote-it-is-in-the-chat-which-says-revised"
    )]
    #[spec_link::spec(
        "proposals/in-the-chat.md",
        "your-answer-shows-in-the-chat-as-a-line-like-the-proposal-s-rather-than-as-a-prompt-you-typed"
    )]
    #[test]
    fn once_a_proposal_is_revised_each_line_says_which_revision_and_what_became_of_it() {
        let mut proposal = protocol::fixtures::proposal("p");
        let first = proposal.current.summary();
        proposal.current.number = RevisionNumber(2);
        let waiting = Proposal { revisions: vec![first.clone(), proposal.current.summary()], ..proposal.clone() };
        chose(&mut proposal, 0, "");
        let answered = Proposal { revisions: vec![first, proposal.current.summary()], ..proposal };

        let first_line = super::standing(&waiting, RevisionNumber::FIRST);
        let lines = [&waiting, &answered].map(|proposal| super::standing(proposal, RevisionNumber(2)));
        let told = super::response_line(Some(&answered), RevisionNumber(2));

        assert_eq!(first_line, "Revision 1 · replaced by revision 2");
        assert_eq!(lines, ["Revision 2 · 2 options · waiting for you", "Revision 2 · Chose A, On the hub"]);
        assert_eq!((told.verb, told.said.as_str()), ("Answered", "Chose A, On the hub, in revision 2"));
        let mut earlier = protocol::fixtures::proposal("p");
        chose(&mut earlier, 1, "");
        let answered_first = earlier.current.summary();
        earlier.current.number = RevisionNumber(2);
        earlier.current.response = None;
        let revised_after = Proposal { revisions: vec![answered_first, earlier.current.summary()], ..earlier };
        let first_line = super::standing(&revised_after, RevisionNumber::FIRST);
        assert_eq!(first_line, "Revision 1 · Chose B, In each client", "an earlier one says what was chosen");
    }

    #[test]
    fn an_answer_whose_proposal_hasnt_come_says_only_that_it_answered_one() {
        let line = super::response_line(None, RevisionNumber::FIRST);

        assert_eq!((line.verb, line.title, line.said.as_str()), ("Answered", None, "a proposal"));
    }
}
