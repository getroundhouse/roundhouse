use protocol::client::proposals::{ProposalRevisions, ProposalRevisionsRead};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{Proposal, ProposalId, ProposalRevision, RevisionNumber, SessionId, Withdrawal, WorkspaceId};
use protocol::worker::{ProposalRecord, Propose, ReadProposal, Revise, Withdraw};

use super::super::{Hub, new_id};
use crate::store::{Made, NewRevision, Revising, Withdrawing};

impl Hub {
    /// Asked again with the same key, it returns the one it made.
    pub(crate) async fn propose(
        self: &std::sync::Arc<Self>,
        workspace_id: &WorkspaceId,
        session_id: SessionId,
        asked: Propose,
    ) -> Result<ProposalRecord, ApiError> {
        let Propose { proposed, call, key, images, attachments } = asked;
        proposed.check()?;
        let (asking, asked_key) = (session_id.clone(), key.clone());
        // Before its images are kept, so asking again for one already made keeps nothing more.
        if let Some(proposal) = self.blocking(move |store| store.proposal_asked(&asking, &asked_key)).await? {
            return Ok(ProposalRecord { proposal, revision: None });
        }
        self.keep_from_agent(&session_id, attachments).await;
        let made_at_ms = self.now_ms();
        let current = ProposalRevision {
            number: RevisionNumber::FIRST,
            changed: String::new(),
            call,
            proposed,
            made_at_ms,
            response: None,
            images,
        };
        let proposal = Proposal {
            id: new_id().into(),
            workspace_id: workspace_id.clone(),
            session_id,
            revisions: vec![current.summary()],
            withdrawn: None,
            current,
            created_at_ms: made_at_ms,
            rev: protocol::model::Rev::default(),
        };
        let (written, told) = self.committing(move |store| store.insert_proposal(&proposal, &key)).await?;
        let proposal = match written {
            Made::New(made) => {
                self.notify(HubNotice::Proposal(made.clone()));
                made
            }
            Made::Earlier(made) => made,
        };
        self.after_judging(told).await;
        Ok(ProposalRecord { proposal, revision: None })
    }

    /// Another chat's proposal is refused as not found, and a withdrawn one as a conflict. Asked again with the same
    /// key, it returns the proposal as it is now.
    pub(crate) async fn revise(
        self: &std::sync::Arc<Self>,
        session_id: &SessionId,
        asked: Revise,
    ) -> Result<ProposalRecord, ApiError> {
        let Revise { id, proposed, changed, call, key, images, attachments } = asked;
        proposed.check()?;
        if changed.trim().is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "say what changed since the revision before"));
        }
        self.read_proposal(session_id, id.clone()).await?;
        self.keep_from_agent(session_id, attachments).await;
        let revision =
            NewRevision { changed: changed.trim().to_string(), call, proposed, made_at_ms: self.now_ms(), images };
        let (written, told) = self.committing(move |store| store.revise_proposal(&id, &revision, &key)).await?;
        let proposal = match written {
            Revising::Wrote(Made::New(made)) => {
                self.notify(HubNotice::Proposal(made.clone()));
                made
            }
            Revising::Wrote(Made::Earlier(made)) => made,
            Revising::Withdrawn(_) => {
                let withdrawn = "you withdrew that proposal, so it can't be revised: propose it again instead";
                return Err(ApiError::new(ErrorCode::Conflict, withdrawn));
            }
        };
        self.after_judging(told).await;
        Ok(ProposalRecord { proposal, revision: None })
    }

    /// Another chat's proposal is refused as not found, one without why as an invalid request, and one the person has
    /// chosen in as a conflict. Asked again, it returns the proposal as it was withdrawn.
    pub(crate) async fn withdraw(&self, session_id: &SessionId, asked: Withdraw) -> Result<ProposalRecord, ApiError> {
        let Withdraw { id, why, call } = asked;
        if why.trim().is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "say why you're withdrawing it"));
        }
        self.read_proposal(session_id, id.clone()).await?;
        let withdrawal = Withdrawal { why: why.trim().to_string(), call, at_ms: self.now_ms() };
        let proposal = match self.blocking(move |store| store.withdraw_proposal(&id, &withdrawal)).await? {
            Withdrawing::Withdrew(withdrawn) => {
                self.notify(HubNotice::Proposal(withdrawn.clone()));
                withdrawn
            }
            Withdrawing::Already(withdrawn) => withdrawn,
            Withdrawing::Settled(_) => {
                let settled = "the person has already answered that proposal, so there's nothing to withdraw";
                return Err(ApiError::new(ErrorCode::Conflict, settled));
            }
        };
        Ok(ProposalRecord { proposal, revision: None })
    }

    /// Only the author may revise or withdraw. Reading a revision has a separate project check.
    pub(crate) async fn read_proposal(&self, session_id: &SessionId, id: ProposalId) -> Result<Proposal, ApiError> {
        let proposal = self.blocking(move |store| store.get_proposal(&id)).await?;
        if proposal.session_id != *session_id {
            return Err(ApiError::new(ErrorCode::NotFound, "that proposal isn't in this chat"));
        }
        Ok(proposal)
    }

    pub(crate) async fn read_proposal_revision(
        &self,
        session_id: &SessionId,
        ReadProposal { id, revision }: ReadProposal,
    ) -> Result<ProposalRecord, ApiError> {
        let caller = self.session_get(session_id.clone()).await?;
        let target = id.clone();
        let missing = Self::read_target_error("proposal");
        let proposal = self.blocking(move |store| store.get_proposal(&target)).await.map_err(missing)?;
        self.project_target(&caller.workspace_id, &proposal.workspace_id).await.map_err(missing)?;
        let Some(number) = revision.filter(|number| *number != proposal.current.number) else {
            return Ok(ProposalRecord { proposal, revision: None });
        };
        let (mut read, _) = self.blocking(move |store| store.proposal_revisions(&id, number, 1)).await?;
        let revision = read
            .pop()
            .filter(|read| read.number == number)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("the proposal has no revision {number}")))?;
        Ok(ProposalRecord { proposal, revision: Some(Box::new(revision)) })
    }

    pub(crate) async fn proposal_revisions(&self, read: ProposalRevisionsRead) -> Result<ProposalRevisions, ApiError> {
        let ProposalRevisionsRead { id, from, limit } = read;
        let limit = limit.clamp(1, ProposalRevisionsRead::MOST);
        let (revisions, newest) = self.blocking(move |store| store.proposal_revisions(&id, from, limit)).await?;
        Ok(ProposalRevisions { revisions, newest })
    }
}
