//! The prompt that tells the agent of an answer is queued in the transaction that keeps the answer, so the agent is
//! told of every answer kept, even after the hub restarts.

use std::sync::Arc;

use protocol::client::proposals::{ProposalAnotherRound, ProposalAnswer, ProposalReply};
use protocol::client::{ApiError, HubNotice};
use protocol::model::{
    AnswerProblem, Choice, ClientMessageId, ClientRequestId, NamedAnswer, Proposal, ProposalId, ProposalResponse,
    ProposalRevision, Response, RevisionNumber, Round,
};
use protocol::prompt::Prompt;

use super::super::{Hub, new_id};
use crate::store::{AnswerToKeep, Answering};

impl Hub {
    pub(crate) async fn answer_proposal(self: &Arc<Self>, answer: ProposalAnswer) -> Result<Proposal, ApiError> {
        let ProposalAnswer { id, revision, chosen, note, client_request_id } = answer;
        let choice = Choice { chosen, note: note.trim().to_string(), at_ms: self.now_ms() };
        self.respond(id, revision, Response::Chose(choice), client_request_id).await
    }

    pub(crate) async fn reply_to_proposal(self: &Arc<Self>, reply: ProposalReply) -> Result<Proposal, ApiError> {
        let ProposalReply { id, revision, answers, note, client_request_id } = reply;
        let response = ProposalResponse { by: None, answers, note: note.trim().to_string(), at_ms: self.now_ms() };
        self.respond(id, revision, Response::Replied(response), client_request_id).await
    }

    pub(crate) async fn ask_another_round(self: &Arc<Self>, round: ProposalAnotherRound) -> Result<Proposal, ApiError> {
        let ProposalAnotherRound { id, revision, note, client_request_id } = round;
        let round = Round { note: note.trim().to_string(), at_ms: self.now_ms() };
        self.respond(id, revision, Response::AnotherRound(round), client_request_id).await
    }

    /// The same request sent again returns the proposal as answered and tells the agent nothing more. One answered by
    /// another request, or revised since `revision`, is refused as a conflict.
    async fn respond(
        self: &Arc<Self>,
        id: ProposalId,
        revision: RevisionNumber,
        response: Response,
        request: ClientRequestId,
    ) -> Result<Proposal, ApiError> {
        let proposal = self.blocking(move |store| store.get_proposal(&id)).await?;
        self.record_response(proposal, revision, response, request).await
    }

    /// The store rechecks the revision and whether it can still take a reply in the same commit as the prompt.
    pub(in crate::hub) async fn record_response(
        self: &Arc<Self>,
        proposal: Proposal,
        revision: RevisionNumber,
        response: Response,
        request: ClientRequestId,
    ) -> Result<Proposal, ApiError> {
        let id = proposal.id;
        let session = self.live_session(&proposal.session_id).await?;
        let message = ClientMessageId::from(new_id());
        let (answering, _) = session
            .queue_with(move |store| {
                let told = |proposal: &Proposal, response: &Response| Prompt::new(told(proposal, response));
                let keep = AnswerToKeep { revision, response: &response, request: &request, message, told: &told };
                Ok(match store.answer_proposal(&id, keep)? {
                    Answering::Kept { proposal, queued } => (Ok((proposal, true)), queued.queuing()),
                    Answering::Again(proposal) => (Ok((proposal, false)), None),
                    Answering::Otherwise(_) => (Err(AnswerProblem::Answered), None),
                    Answering::Revised(proposal) => {
                        (Err(AnswerProblem::Revised { newest: proposal.current.number }), None)
                    }
                    Answering::Withdrawn(_) => (Err(AnswerProblem::Withdrawn), None),
                    Answering::Refused(problem) => (Err(problem), None),
                })
            })
            .await?;
        let (proposal, new) = answering?;
        if new {
            self.notify(HubNotice::Proposal(proposal.clone()));
            // The agent's to have it at its next chance, steering it as the person's own prompt would. It's queued
            // first, with the answer, so it's sent even if this hub goes away now.
            session.send_the_hubs_soon();
        }
        Ok(proposal)
    }
}

/// The note is left to the tool, so the prompt stays short however long the note is.
pub(super) fn told(proposal: &Proposal, response: &Response) -> String {
    let title = proposal.current.proposed.title.trim();
    let link = protocol::link::Link::Proposal(proposal.id.clone());
    // Once there are several, the revision the person read, which may not be the newest when the agent reads this.
    let which = if proposal.revised() {
        format!("revision {} of your proposal \"{title}\" ({link})", proposal.current.number)
    } else {
        format!("your proposal \"{title}\" ({link})")
    };
    if let Some(chat) = response.by() {
        let sender = protocol::link::Link::Session(chat.clone());
        return format!(
            "The agent in {sender} replied to {which}. Read its answers and note with get_proposal for revision {}.",
            proposal.current.number
        );
    }
    let reads = if proposal.revised() {
        format!("get_proposal reads, given revision {}", proposal.current.number)
    } else {
        "get_proposal reads".to_string()
    };
    let choice = match response {
        Response::Chose(choice) => choice,
        Response::Replied(reply) => {
            let revision = proposal.current.number;
            let answers = reply.named(&proposal.current.proposed);
            let summary = if answers.iter().any(NamedAnswer::answered) {
                let parts = answers
                    .iter()
                    .map(|answer| match answer {
                        NamedAnswer::Chosen(c) => format!("I chose {}, {}, for {}.", c.letter, c.label, c.header),
                        NamedAnswer::Written { header, .. } => format!("I wrote my own answer for {header}."),
                        NamedAnswer::Undecided { header } => format!("I left {header} undecided."),
                        NamedAnswer::Unknown => "This version can’t describe one answer.".into(),
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                let note = if reply.note.is_empty() { "" } else { " I also left a note on the proposal." };
                format!("{parts}{note}")
            } else {
                "I left a note without answering any questions.".to_string()
            };
            return format!("I replied to {which}. {summary} Read my reply with get_proposal for revision {revision}.");
        }
        Response::AnotherRound(_) => {
            return format!(
                "I'd like another round of {which}, without choosing yet. My note says what to change, which {reads}. \
                 Then revise it with revise_proposal."
            );
        }
        Response::Unknown => return format!("I responded to {which}, which {reads}."),
    };
    let answered_revision = ProposalRevision { response: Some(response.clone()), ..proposal.current.clone() };
    let chosen = answered_revision.chosen_in_words().unwrap_or_default();
    let said = match proposal.current.proposed.questions.as_slice() {
        [_] => format!("I chose {chosen}, in {which}."),
        _ => format!("In {which}, I chose {chosen}."),
    };
    if choice.note.is_empty() { said } else { format!("{said} I wrote a note with it, which {reads}.") }
}
