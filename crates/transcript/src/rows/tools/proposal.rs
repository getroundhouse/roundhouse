//! The line is drawn from the proposal's record, which names the call that wrote each revision, and doesn't open, since
//! what the agent wrote is read in the tab. A call whose proposal hasn't come, or which the hub refused, is drawn as
//! any other tool's.
//!
//! The prompt the hub sent the agent to say what was chosen is drawn as a line like it, where the agent took it, rather
//! than as something the person said, since they answered in the tab.

use client_core::calls::count;
use client_core::session_log::PromptState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, ElementId, IntoElement as _, Window};
use protocol::model::{
    NamedAnswer, Proposal, ProposalId, ResponseSummary, RevisionNumber, RevisionStanding, RevisionSummary, Seq,
    chosen_in_words,
};

use super::super::Shared;
use super::super::around::Answers;
use super::Toggle;
use super::line::{call_line, hubs_prompt, open_button};
use crate::transcript::{Did, ProposalCall};
use crate::{PROPOSAL_ICON, TranscriptEvent};

/// It doesn't open, and has Open at its end.
pub(super) fn draw(call: &ProposalCall, toggle: &Toggle) -> AnyElement {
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
    let line = call_line(ElementId::Name(id.into()), PROPOSAL_ICON, verb)
        .copies(title.clone())
        .chip(look::chip(look::ChipKind::Proposal, look::ChipSize::Regular, title))
        .note(said)
        .action(open(&proposal.id, button, toggle.shared));
    // It doesn't open, since what the agent wrote is read in the tab, which Open brings up. A call that failed made no
    // proposal, so there's nothing under it to say either.
    line.opens(false).accessibility_label(label).placed_with(&toggle.shared.line_text).into_any_element()
}

const NEVER_GOT: &str = "The agent stopped before it read this, so it never got your answer. Ask it to read the \
    proposal, which keeps it.";

/// Faint until the agent has it, in `state`, and saying so when it never got it.
pub(in super::super) fn answered(
    seq: Seq,
    answers: &Answers,
    state: PromptState,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let ResponseLine { verb, title, said } = response_line(answers.proposal.as_deref(), answers.revision);
    let label = match &title {
        Some(title) => format!("{verb} {title}: {said}"),
        None => format!("{verb} {said}"),
    };
    let id = ElementId::Name(format!("answered-proposal/{seq}").into());
    let line = call_line(id, PROPOSAL_ICON, verb)
        .when_some(title, |line, title| line.chip(look::chip(look::ChipKind::Proposal, look::ChipSize::Regular, title)))
        .note(said);
    let (line, label, message) = if let Some(chip) = &answers.by {
        let id = ElementId::Name(format!("proposal-by/{seq}").into());
        let line = line.set_apart("by").chip(shared.chip(chip, id));
        let message =
            "The agent stopped before it read this reply. Ask it to read the proposal, which keeps the reply.";
        (line, format!("{label} by {}", chip.name()), message)
    } else {
        (line, label, NEVER_GOT)
    };
    // Its own ID, since the proposal's line has one too.
    let line = line.action(open(&answers.id, ElementId::Name(format!("open-response/{seq}").into()), shared));
    let line = line.opens(false).accessibility_label(label).placed_with(&shared.line_text);
    let never_got = (ElementId::Name(format!("answer-never-got/{seq}").into()), message);
    hubs_prompt(line, state, never_got, window, cx).into_any_element()
}

/// The newest says the agent withdrew it, as the tab does, if it did. Otherwise a revision says what was said to it, or
/// else the newest what it asks and that it waits, and an earlier one that the next replaced it before they answered.
fn standing(proposal: &Proposal, revision: RevisionNumber) -> String {
    let newest = revision == proposal.current.number;
    let withdrawn = newest && matches!(proposal.standing(), RevisionStanding::Withdrawn(_));
    let said = match responded(proposal, revision) {
        _ if withdrawn => format!("{} · withdrawn", asks(proposal)),
        Some((_, said)) => said,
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
    let (verb, said) = responded(proposal, revision).unwrap_or_else(|| ("Answered", String::new()));
    let said = if proposal.revised() { format!("{said}, in revision {revision}") } else { said };
    ResponseLine { verb, title: Some(proposal.current.proposed.title.trim().to_string()), said }
}

/// The call and its reply in the chat use the same description.
fn responded(proposal: &Proposal, revision: RevisionNumber) -> Option<(&'static str, String)> {
    let (said, note) = match summary(proposal, revision)?.response? {
        ResponseSummary::Chose { chosen, note, .. } => (format!("Chose {}", chosen_in_words(&chosen)), note),
        ResponseSummary::Replied { answers, note, .. } => {
            let count = answers.iter().filter(|answer| answer.answered()).count();
            let choice = match answers.as_slice() {
                [NamedAnswer::Chosen(c)] => Some(format!("{}, {}", c.letter, c.label)),
                _ => None,
            };
            return Some(reply_words(answers.len(), count, choice, !note.is_empty()));
        }
        ResponseSummary::AnotherRound { .. } => return Some(("Replied", "Another round, with a note".to_string())),
        ResponseSummary::Unknown => return Some(("Answered", "Responded".to_string())),
    };
    let said = if note.is_empty() { said } else { format!("{said} · with a note") };
    Some(("Answered", said))
}

fn reply_words(total: usize, count: usize, choice: Option<String>, with_note: bool) -> (&'static str, String) {
    if count == 0 {
        return ("Replied", "Note only".into());
    }
    let mut words = match choice {
        Some(option) => format!("Chose {option}"),
        None if total == 1 => "Written answer".into(),
        None => format!("{count} of {total} questions"),
    };
    if with_note {
        words.push_str(" · with a note");
    }
    ("Answered", words)
}

/// The other chat's proposal lives outside this chat's subscription. Its receipt names the exact destination.
pub(super) fn sent(
    receipt: client_core::calls::ProposalReply,
    input: &serde_json::Value,
    answer: &super::Answer,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let (verb, said) = reply_words(receipt.questions, receipt.answers, receipt.choice, receipt.with_note);
    let proposal = client_ui::LinkedProposal { id: receipt.proposal, title: receipt.title.clone() };
    let target = client_ui::Destination::Proposal(receipt.workspace, receipt.chat, proposal);
    let go = toggle.shared.go_to();
    let button = open_button(toggle.key.element("open-answered-proposal")).on_click(move |_, _, cx| {
        cx.stop_propagation();
        go(target.clone(), cx);
    });
    let label = format!("{verb} {}: {said}", receipt.title);
    let line = call_line(toggle.line_id(), PROPOSAL_ICON, verb)
        .chip(look::chip(look::ChipKind::Proposal, look::ChipSize::Regular, receipt.title))
        .note(said)
        .action(button)
        .accessibility_label(label)
        .shows_output(true);
    let opened = || Some(super::other::opened(input, Some(answer), toggle, window, cx).into_any_element());
    super::line::drawn(line, Some(answer), opened, toggle, window, cx)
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

fn open(proposal: &ProposalId, button: ElementId, shared: &Shared) -> look::Button {
    let (this, id) = (shared.this.clone(), proposal.clone());
    open_button(button).tooltip("Open in the proposal tab").on_click(move |_, _, cx| {
        // The line under it would take the click too.
        cx.stop_propagation();
        let proposal = id.clone();
        let _ = this.update(cx, |_, cx| cx.emit(TranscriptEvent::OpenProposal { proposal }));
    })
}

#[cfg(test)]
mod tests {
    use protocol::model::{Proposal, Response, RevisionNumber, Round, Withdrawal};

    /// Withdrawn after the person asked for another round, as the agent may when the round shows it isn't needed: the
    /// proposal's line says withdrawn, as its tab does, rather than what was said to it.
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
}
