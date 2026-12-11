//! The prompt that tells the agent of an answer is queued in the transaction that keeps the answer, so the agent is
//! told of every answer kept, even after the hub restarts.

use std::sync::Arc;

use protocol::client::proposals::{ProposalAnotherRound, ProposalAnswer};
use protocol::client::{ApiError, HubNotice};
use protocol::model::{
    AnswerProblem, Choice, ClientMessageId, ClientRequestId, Proposal, ProposalId, ProposalRevision, Response,
    RevisionNumber, Round,
};
use protocol::prompt::Prompt;
use tracing::warn;

use super::super::{Hub, new_id};
use crate::store::{AnswerToKeep, Answering};

impl Hub {
    pub(crate) async fn answer_proposal(self: &Arc<Self>, answer: ProposalAnswer) -> Result<Proposal, ApiError> {
        let ProposalAnswer { id, revision, chosen, note, client_request_id } = answer;
        let choice = Choice { chosen, note: note.trim().to_string(), at_ms: self.now_ms() };
        self.respond(id, revision, Response::Chose(choice), client_request_id).await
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
        let lookup = id.clone();
        let proposal = self.blocking(move |store| store.get_proposal(&lookup)).await?;
        // The store checks it, against the revision as it keeps it, with whether it's answered already or revised
        // since.
        let session = self.live_session(&proposal.session_id).await?;
        let message = ClientMessageId::from(new_id());
        let queued_as = message.clone();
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
            // The agent's to have it at its next chance, steering it as the person's own prompt would, and only a held
            // queue keeps it there. It's queued first, with the answer, so it's sent even if this hub goes away now.
            if let Err(e) = session.send_now_unless_held(queued_as).await {
                warn!(
                    name: "proposal.answer_unsent",
                    session_id = %proposal.session_id,
                    error = e.message,
                    "Couldn't send the answer to a proposal now"
                );
            }
        }
        Ok(proposal)
    }
}

/// The note is left to the tool, so the prompt stays short however long the note is.
pub(super) fn told(proposal: &Proposal, response: &Response) -> String {
    let title = proposal.current.proposed.title.trim();
    // Once there are several, the revision the person read, which may not be the newest when the agent reads this.
    let which = if proposal.revised() {
        format!("revision {} of your proposal \"{title}\" ({})", proposal.current.number, proposal.id)
    } else {
        format!("your proposal \"{title}\" ({})", proposal.id)
    };
    let reads = if proposal.revised() {
        format!("get_proposal reads, given revision {}", proposal.current.number)
    } else {
        "get_proposal reads".to_string()
    };
    let choice = match response {
        Response::Chose(choice) => choice,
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
