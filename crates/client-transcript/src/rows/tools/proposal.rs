//! A proposal's title opens its tab. Its own chat shows the standing of each revision and the reply the agent
//! received. In the chat that sent a reply, the rest of the row opens the call's input and output.

use ::transcript::calls::count;
use client_core::transcript_log::PromptState;
use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, App, ElementId, IntoElement as _, Window};
use protocol::model::{
    ChosenOption, NamedAnswer, Proposal, ProposalId, ResponseSummary, RevisionNumber, RevisionStanding,
    RevisionSummary, Seq, chosen_in_words,
};

use super::super::Shared;
use super::super::around::{Answers, Standing};
use super::Toggle;
use super::line::{call_line, hubs_prompt, incoming};
use crate::TranscriptEvent;
use crate::find::{self, FindLook, Part};
use crate::item_key::ItemKey;
use crate::transcript::{Did, ProposalCall};

pub(super) fn draw(call: &ProposalCall, toggle: &Toggle) -> AnyElement {
    let ProposalCall { proposal, did } = call;
    let title = proposal.current.proposed.title.trim().to_string();
    let (icon, verb, said, id, link) = match *did {
        Did::Wrote(revision) => {
            let (icon, verb, id) = match revision {
                RevisionNumber::FIRST => (IconName::MessageSquarePlus, "Proposed", format!("proposed/{}", proposal.id)),
                _ => (IconName::Pencil, "Revised", format!("revised/{}/{revision}", proposal.id)),
            };
            (icon, verb, standing(proposal, revision), id, opens(&proposal.id, revision))
        }
        Did::Withdrew => {
            let why = proposal.withdrawn.as_ref().map(|withdrawal| withdrawal.why.trim().to_string());
            let link = ElementId::Name(format!("open-withdrawn/{}", proposal.id).into());
            (IconName::MessageSquareX, "Withdrew", why.unwrap_or_default(), format!("withdrew/{}", proposal.id), link)
        }
    };
    let label = format!("{verb} {title}: {said}");
    call_line(ElementId::Name(id.into()), icon, verb)
        .copies(title.clone())
        .chip(local(&proposal.id, title, link, toggle.shared))
        .note(said)
        .opens(false)
        .accessibility_label(label)
        .placed_with(&toggle.shared.line_text)
        .into_any_element()
}

fn missed_answer(answers: &Answers) -> &'static str {
    if answers.proposal.as_ref().is_some_and(|proposal| {
        proposal.current.number == answers.revision && proposal.standing() == RevisionStanding::Waiting
    }) {
        "Your answer never reached the agent. You can reply again."
    } else {
        "Your answer never reached the agent."
    }
}

/// Faint until the agent has it and saying so when it never got it.
pub(in super::super) fn answered(
    seq: Seq,
    answers: &Answers,
    standing: &Standing,
    find: &FindLook,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> AnyElement {
    // A later answer to the same revision belongs only to its own line.
    let mut response = response_line(answers.proposal.as_deref(), answers.revision);
    if standing.state == PromptState::Dropped {
        response.verb = Style::Incoming.answered();
        response.said.clear();
    }
    let verb = response.verb;
    let (sender, words, message) = if let Some(chat) = &answers.by {
        let message = "This reply never reached the agent.";
        let id = ElementId::Name(format!("proposal-by/{seq}").into());
        (Some(shared.sender(chat, id)), verb.to_owned(), message)
    } else {
        (None, format!("You {verb}"), missed_answer(answers))
    };
    let id = ElementId::Name(format!("open-response/{seq}").into());
    let (title, detail) = match response.title {
        Some(title) => (title, (!response.said.is_empty()).then_some(response.said.as_str())),
        None => ("a proposal".into(), None),
    };
    let subject = local(&answers.id, title.clone(), id, shared);
    let subject = if answers.proposal.is_some() {
        let marks = find.marks(&(ItemKey::Event(seq, 0), Part::Title), &title);
        if marks.is_empty() { subject } else { subject.marked_label(find::marked(title.into(), &marks, &[], None)) }
    } else {
        subject
    };
    let line = incoming(sender, words, Some(subject), detail)
        .identified(ElementId::Name(format!("answered-proposal/{seq}").into()));
    let never_got = (ElementId::Name(format!("answer-never-got/{seq}").into()), message);
    hubs_prompt(line, standing, never_got, window, cx).into_any_element()
}

/// The newest says the agent withdrew it, as the tab does, if it did. Otherwise a revision says what was said to it, or
/// else the newest what it asks and that it waits, and an earlier one that the next replaced it before they answered.
fn standing(proposal: &Proposal, revision: RevisionNumber) -> String {
    let newest = revision == proposal.current.number;
    let withdrawn = newest && matches!(proposal.standing(), RevisionStanding::Withdrawn(_));
    let said = match responded(proposal, revision, Style::Summary) {
        _ if withdrawn => format!("{} · withdrawn", asks(proposal)),
        Some((_, said)) => said,
        None if newest => format!("{} · waiting for you", asks(proposal)),
        None => format!("replaced by revision {}", revision.next()),
    };
    if proposal.revised() { format!("Revision {revision} · {said}") } else { said }
}

/// A response as the chat it was sent to says it.
pub(crate) struct ResponseLine {
    pub(crate) verb: &'static str,
    pub(crate) title: Option<String>,
    /// What the response was, in which revision once there are several, or only that it answers a proposal, until its
    /// record has come.
    pub(crate) said: String,
}

pub(crate) fn response_line(proposal: Option<&Proposal>, revision: RevisionNumber) -> ResponseLine {
    let style = Style::Incoming;
    let Some(proposal) = proposal else {
        return ResponseLine { verb: style.answered(), title: None, said: "a proposal".to_string() };
    };
    let (verb, said) = responded(proposal, revision, style).unwrap_or_else(|| (style.answered(), String::new()));
    let said = if proposal.revised() { format!("{said}, in revision {revision}") } else { said };
    ResponseLine { verb, title: Some(proposal.current.proposed.title.trim().to_string()), said }
}

#[derive(Clone, Copy)]
enum Style {
    Summary,
    Incoming,
}

impl Style {
    fn answered(self) -> &'static str {
        match self {
            Self::Summary => "Answered",
            Self::Incoming => "answered",
        }
    }

    fn replied(self) -> &'static str {
        match self {
            Self::Summary => "Replied",
            Self::Incoming => "replied to",
        }
    }

    fn choice(self, choice: &ChosenOption) -> String {
        match self {
            Self::Summary => format!("Chose {}, {}", choice.letter, choice.label),
            Self::Incoming => format!("{} · {}", choice.letter, choice.label),
        }
    }
}

fn responded(proposal: &Proposal, revision: RevisionNumber, style: Style) -> Option<(&'static str, String)> {
    let (said, note) = match summary(proposal, revision)?.response? {
        ResponseSummary::Chose { chosen, note, .. } => {
            let said = match chosen.as_slice() {
                [c] => style.choice(c),
                _ => format!("Chose {}", chosen_in_words(&chosen)),
            };
            (said, note)
        }
        ResponseSummary::Replied { answers, note, .. } => {
            let count = answers.iter().filter(|answer| answer.answered()).count();
            let choice = match answers.as_slice() {
                [NamedAnswer::Chosen(c)] => Some(style.choice(c)),
                _ => None,
            };
            return Some(reply_words(style, answers.len(), count, choice, !note.is_empty()));
        }
        ResponseSummary::AnotherRound { .. } => {
            return Some((style.replied(), "Another round, with a note".to_string()));
        }
        ResponseSummary::Unknown => return Some((style.answered(), "Responded".to_string())),
    };
    let said = if note.is_empty() { said } else { format!("{said} · with a note") };
    Some((style.answered(), said))
}

fn reply_words(
    style: Style,
    total: usize,
    count: usize,
    choice: Option<String>,
    with_note: bool,
) -> (&'static str, String) {
    if count == 0 {
        return (style.replied(), "Note only".into());
    }
    let mut words = match choice {
        Some(option) => option,
        None if total == 1 => "Written answer".into(),
        None => format!("{count} of {total} questions"),
    };
    if with_note {
        words.push_str(" · with a note");
    }
    (style.answered(), words)
}

/// The other chat's proposal lives outside this chat's subscription. Its receipt names the exact destination.
pub(super) fn sent(
    receipt: ::transcript::calls::ProposalReply,
    input: &serde_json::Value,
    answer: &super::Answer,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let (verb, said) = reply_words(
        Style::Summary,
        receipt.questions,
        receipt.answers,
        receipt.choice.map(|c| format!("Chose {c}")),
        receipt.with_note,
    );
    let proposal = client_ui::LinkedProposal { id: receipt.proposal, title: receipt.title.clone() };
    let target = client_ui::Destination::Proposal(receipt.workspace, receipt.chat, proposal);
    let go = toggle.shared.go_to();
    let label = format!("{verb} {}: {said}", receipt.title);
    let chip = look::chip(look::ChipKind::Proposal, look::ChipSize::Regular, receipt.title)
        .on_click(toggle.key.element("open-answered-proposal"), move |cx| go(target.clone(), cx));
    let line = call_line(toggle.line_id(), IconName::Reply, verb)
        .chip(chip)
        .note(said)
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

/// The ID of the chip that opens the proposal, by the revision too on a revision after the first, since its proposal
/// has a line for each.
fn opens(proposal: &ProposalId, revision: RevisionNumber) -> ElementId {
    let link = match revision {
        RevisionNumber::FIRST => format!("open-proposal/{proposal}"),
        revision => format!("open-proposal/{proposal}/{revision}"),
    };
    ElementId::Name(link.into())
}

fn local(proposal: &ProposalId, title: String, link: ElementId, shared: &Shared) -> look::Chip {
    let (this, id) = (shared.this.clone(), proposal.clone());
    look::chip(look::ChipKind::Proposal, look::ChipSize::Regular, title).on_click(link, move |cx| {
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
