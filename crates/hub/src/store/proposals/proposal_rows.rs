use protocol::client::listed::ProposalListing;
use protocol::event::LinkedImage;
use protocol::model::{
    AnswerProblem, AskKey, ChatId, ChatNews, ClientMessageId, ClientRequestId, Proposal, ProposalId, Proposed,
    Response, Rev, RevisionNumber, RevisionStanding, ToolUseId, Withdrawal,
};
use protocol::prompt::{Prompt, PromptFrom};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::super::follows::chats::{inform_on, preview};
use super::super::made::Made;
use super::super::scheduling::{Schedule, submit_in};
use super::super::{Columns, Fact, Judged, OneValue, Saved, Store, StoreError, lock};
use super::proposal_reads::{PROPOSAL_WITH_NEWEST, proposal_columns, proposal_from_row, proposal_on, with_summaries};
use crate::scheduling::{Submission, Timing};

pub struct AnswerToKeep<'a> {
    pub revision: RevisionNumber,
    pub response: &'a Response,
    /// The request that gave it, which the same request sent again is known by.
    pub request: &'a ClientRequestId,
    /// The prompt's ID.
    pub message: ClientMessageId,
    /// Written from the proposal as the commit that keeps the answer reads it.
    pub told: fn(&Proposal, &Response) -> String,
}

pub enum Revising {
    /// Wrote it, or found the one the same ask wrote before.
    Wrote(Made<Proposal>),
    Withdrawn(Proposal),
}

pub enum Withdrawing {
    Withdrew(Proposal),
    Already(Proposal),
    /// The person has chosen in its newest revision.
    Settled(Proposal),
}

/// The store numbers it, one past the newest.
pub struct NewRevision {
    pub changed: String,
    pub call: Option<ToolUseId>,
    pub proposed: Proposed,
    pub made_at_ms: i64,
    pub images: Vec<LinkedImage>,
}

/// Takes back the answer to a proposal's revision on `conn`, as the prompt that would tell its agent ends undelivered
/// in the same commit, so it waits for the person again, and the request that answered it can answer it
/// afresh.
pub(in super::super) fn take_back_answer_on(
    conn: &Connection,
    id: &ProposalId,
    revision: RevisionNumber,
) -> Result<Proposal, StoreError> {
    conn.execute(
        "UPDATE proposal_revisions SET undelivered_response = response, response = NULL, response_request = NULL
             WHERE proposal_id = ? AND number = ? AND response IS NOT NULL",
        params![id.as_str(), revision.0],
    )?;
    proposal_on(conn, id)
}

/// Tells the chat's followers of the revision its agent just wrote.
fn written_on(tx: &Transaction<'_>, proposal: &Proposal, at_ms: i64) -> Result<Judged, StoreError> {
    let mut told = inform_on(tx, &proposal.chat_id, at_ms, || {
        let (title, omitted_chars) = preview(&proposal.current.proposed.title);
        Ok(ChatNews::Proposed {
            proposal: proposal.id.clone(),
            revision: proposal.current.number,
            title,
            omitted_chars,
        })
    })?;
    told.proposals.push(proposal.clone());
    Ok(told)
}

impl Store {
    pub fn proposal_asked(&self, chat_id: &ChatId, key: &AskKey) -> Result<Option<Proposal>, StoreError> {
        let conn = lock(&self.reader);
        let made = conn
            .query_row(
                "SELECT id FROM proposals WHERE session_id = ? AND ask_key = ?",
                params![chat_id.as_str(), key.as_str()],
                OneValue::read::<String>,
            )
            .optional()?;
        made.map(|id| proposal_on(&conn, &id.into())).transpose()
    }

    /// Records the proposal, or returns the one its chat's ask with `key` made already.
    pub fn insert_proposal(&self, proposal: &Proposal, key: &AskKey) -> Result<(Made<Proposal>, Judged), StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let earlier = tx
            .query_row(
                "SELECT id FROM proposals WHERE session_id = ? AND ask_key = ?",
                params![proposal.chat_id.as_str(), key.as_str()],
                OneValue::read::<String>,
            )
            .optional()?;
        if let Some(earlier) = earlier {
            return Ok((Made::Earlier(proposal_on(&tx, &earlier.into())?), Judged::default()));
        }
        tx.execute(
            "INSERT INTO proposals (id, workspace_id, session_id, ask_key, created_at_ms) VALUES (?, ?, ?, ?, ?)",
            params![
                proposal.id.as_str(),
                proposal.workspace_id.as_str(),
                proposal.chat_id.as_str(),
                key.as_str(),
                proposal.created_at_ms,
            ],
        )?;
        let first = &proposal.current;
        tx.execute(
            "INSERT INTO proposal_revisions (proposal_id, number, call, proposed, made_at_ms, images)
                 VALUES (?, ?, ?, ?, ?, ?)",
            params![
                proposal.id.as_str(),
                first.number.0,
                first.call.as_ref().map(ToolUseId::as_str),
                serde_json::to_string(&first.proposed)?,
                first.made_at_ms,
                (!first.images.is_empty()).then(|| serde_json::to_string(&first.images)).transpose()?,
            ],
        )?;
        let made = proposal_on(&tx, &proposal.id)?;
        let told = written_on(&tx, &made, self.clock.now_ms())?;
        self.commit_rpc(tx, || Saved::Proposal(proposal.id.clone()))?;
        Ok((Made::New(made), told))
    }

    /// Sends the prompt that tells its agent in the same commit, so no answer is kept without it. The answer is checked
    /// against the revision in that commit too, since an answer can be taken back after a copy was read. The request
    /// that answered it already changes nothing.
    pub(crate) fn answer_proposal(
        &self,
        chat: &mut Schedule,
        id: &ProposalId,
        answer: AnswerToKeep<'_>,
    ) -> Result<Proposal, StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            tx.receipt(Saved::Proposal(id.clone()));
            let earlier = proposal_on(tx, id)?;
            let by: Option<String> = tx
                .query_row(
                    "SELECT response_request FROM proposal_revisions WHERE proposal_id = ? AND number = ?",
                    params![id.as_str(), answer.revision.0],
                    OneValue::read,
                )
                .optional()?
                .ok_or_else(|| StoreError::NotFound {
                    kind: "proposal revision",
                    id: format!("{id} {}", answer.revision),
                })?;
            if by.as_deref() == Some(answer.request.as_str()) {
                return Ok(earlier);
            }
            let problem = if answer.revision != earlier.current.number {
                Some(AnswerProblem::Revised { newest: earlier.current.number })
            } else if earlier.withdrawn.is_some() {
                Some(AnswerProblem::Withdrawn)
            } else if earlier.current.response.is_some() {
                Some(AnswerProblem::Answered)
            } else {
                earlier.current.proposed.check_response(answer.response).err()
            };
            if let Some(problem) = problem {
                return Err(problem.into());
            }
            tx.execute(
                "UPDATE proposal_revisions SET response = ?, response_request = ?, undelivered_response = NULL
                 WHERE proposal_id = ? AND number = ?",
                params![
                    serde_json::to_string(answer.response)?,
                    answer.request.as_str(),
                    id.as_str(),
                    answer.revision.0
                ],
            )?;
            let from = PromptFrom::ProposalResponse {
                proposal: id.clone(),
                revision: answer.revision,
                by: answer.response.by().cloned(),
            };
            let prompt = Prompt::new((answer.told)(&earlier, answer.response));
            submit_in(tx, chat, now, saved, &Submission::new(answer.message, prompt, from, Timing::Now))?;
            let answered = proposal_on(tx, id)?;
            tx.told(Judged { proposals: vec![answered.clone()], ..Judged::default() });
            Ok(answered)
        })
    }

    /// Numbered one past the newest it has, unless its chat's ask with `key` wrote one already, or the agent has
    /// withdrawn it.
    pub fn revise_proposal(
        &self,
        id: &ProposalId,
        revision: &NewRevision,
        key: &AskKey,
    ) -> Result<(Revising, Judged), StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let earlier = proposal_on(&tx, id)?;
        let asked: Option<u32> = tx
            .query_row(
                "SELECT number FROM proposal_revisions WHERE proposal_id = ? AND ask_key = ?",
                params![id.as_str(), key.as_str()],
                OneValue::read,
            )
            .optional()?;
        if asked.is_some() {
            return Ok((Revising::Wrote(Made::Earlier(earlier)), Judged::default()));
        }
        if earlier.withdrawn.is_some() {
            return Ok((Revising::Withdrawn(earlier), Judged::default()));
        }
        tx.execute(
            "INSERT INTO proposal_revisions (proposal_id, number, call, proposed, made_at_ms, images, changed, ask_key)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                id.as_str(),
                earlier.current.number.next().0,
                revision.call.as_ref().map(ToolUseId::as_str),
                serde_json::to_string(&revision.proposed)?,
                revision.made_at_ms,
                (!revision.images.is_empty()).then(|| serde_json::to_string(&revision.images)).transpose()?,
                (!revision.changed.is_empty()).then_some(revision.changed.as_str()),
                key.as_str(),
            ],
        )?;
        let made = proposal_on(&tx, id)?;
        let told = written_on(&tx, &made, self.clock.now_ms())?;
        self.commit_rpc(tx, || Saved::Proposal(id.clone()))?;
        Ok((Revising::Wrote(Made::New(made)), told))
    }

    /// Withdraws the proposal, unless it's withdrawn already or the person has chosen in its newest revision.
    /// Checked in the commit that withdraws it, so an answer given meanwhile is never withdrawn under.
    pub fn withdraw_proposal(&self, id: &ProposalId, withdrawal: &Withdrawal) -> Result<Withdrawing, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let earlier = proposal_on(&tx, id)?;
        match earlier.standing() {
            RevisionStanding::Waiting | RevisionStanding::AnotherRound(_) => {}
            RevisionStanding::Withdrawn(_) => return Ok(Withdrawing::Already(earlier)),
            RevisionStanding::Chose(_) | RevisionStanding::Replied(_) | RevisionStanding::Responded => {
                return Ok(Withdrawing::Settled(earlier));
            }
        }
        tx.execute(
            "UPDATE proposals SET withdrawn = ? WHERE id = ?",
            params![serde_json::to_string(withdrawal)?, id.as_str()],
        )?;
        let withdrawn = proposal_on(&tx, id)?;
        tx.commit()?;
        self.chat_changed(&withdrawn.chat_id, &withdrawn.workspace_id, &[Fact::Proposals]);
        Ok(Withdrawing::Withdrew(withdrawn))
    }

    pub(crate) fn list_proposal(&self, id: ProposalId) -> Result<ProposalListing, StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        let listing = match super::proposal_reads::newest(&tx, &id)? {
            Some(proposal) => ProposalListing::from(&proposal),
            None => ProposalListing { id, summary: None, rev: super::super::current_rev(&tx)? },
        };
        tx.commit()?;
        Ok(listing)
    }

    pub fn get_proposal(&self, id: &ProposalId) -> Result<Proposal, StoreError> {
        proposal_on(&lock(&self.reader), id)
    }
}

/// Oldest first, each with its newest revision. Only those changed since `after`, if it's given.
pub(in crate::store) fn proposals_of(
    conn: &Connection,
    chat_id: &ChatId,
    after: Option<Rev>,
) -> Result<Vec<Proposal>, StoreError> {
    let proposals = conn
        .prepare_cached(&format!(
            "SELECT {} FROM {PROPOSAL_WITH_NEWEST}
                 WHERE p.session_id = ?1 AND (?2 IS NULL OR p.rev > ?2) ORDER BY p.created_at_ms, p.rowid",
            proposal_columns()
        ))?
        .query_map(params![chat_id.as_str(), after.map(|rev| rev.get().cast_signed())], proposal_from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    proposals.into_iter().map(|proposal| with_summaries(conn, proposal)).collect()
}

impl Store {
    /// Read only the keys. Lists need neither the Markdown nor the previous responses.
    pub(crate) fn pending_proposals(
        &self,
        project: Option<&protocol::model::ProjectId>,
    ) -> Result<std::collections::HashMap<ChatId, Vec<protocol::worker::reads::ProposalAt>>, StoreError> {
        use protocol::worker::reads::ProposalAt;

        use super::super::{ByColumn, columns};
        columns! { struct Keys { session_id = "p.session_id", id = "p.id", number = "r.number" } }
        let conn = lock(&self.reader);
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {} FROM {PROPOSAL_WITH_NEWEST}
             JOIN workspaces w ON p.workspace_id=w.id
             WHERE (?1 IS NULL OR w.project_id=?1) AND p.withdrawn IS NULL AND r.response IS NULL
             ORDER BY p.created_at_ms, p.rowid",
            Keys::LIST
        ))?;
        let mut rows = stmt.query([project.map(protocol::model::ProjectId::as_str)])?;
        let c = Keys::at(0);
        let mut pending = std::collections::HashMap::new();
        while let Some(row) = rows.next()? {
            let chat = ChatId::from(row.at::<String>(c.session_id)?);
            pending.entry(chat).or_insert_with(Vec::new).push(ProposalAt {
                proposal: row.at::<String>(c.id)?.into(),
                revision: RevisionNumber(row.at(c.number)?),
            });
        }
        Ok(pending)
    }

    pub(crate) fn pending_for_agent(&self, id: &ChatId) -> Result<Vec<Proposal>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM {PROPOSAL_WITH_NEWEST}
            WHERE p.session_id=? AND p.withdrawn IS NULL AND r.response IS NULL ORDER BY p.created_at_ms, p.rowid",
            proposal_columns()
        ))?;
        let rows = statement.query_map([id.as_str()], proposal_from_row)?;
        rows.map(|row| with_summaries(&conn, row?)).collect()
    }
}
