use protocol::client::proposals::{History, ProposalRef, RevisionsOutcome};
use protocol::model::{
    Proposal, ProposalId, ProposalRevision, Proposed, Response, RevisionNumber, RevisionSummary, SessionId,
};
use protocol::worker::{ProposalRecord, ReadProposal};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};

use super::super::{At, ByColumn, Column, Columns, Store, StoreError, columns, json_at, lock, rev_of};

columns! {
    /// The columns of `proposals`, as `p`, which a read takes with its newest revision's [`RevisionColumns`] after
    /// them.
    struct ProposalColumns {
        id = "p.id", workspace_id = "p.workspace_id", session_id = "p.session_id", created_at_ms = "p.created_at_ms",
        rev = "p.rev", withdrawn = "p.withdrawn",
    }
}

columns! {
    /// The columns of `proposal_revisions`, as `r`.
    struct RevisionColumns {
        number = "r.number", call = "r.call", proposed = "r.proposed", made_at_ms = "r.made_at_ms",
        response = "r.response", images = "r.images", changed = "r.changed",
    }
}

columns! {
    struct SummaryColumns { number, call, made_at_ms, response, proposed }
}

pub(super) const PROPOSAL_WITH_NEWEST: &str = "proposals p JOIN proposal_revisions r ON r.proposal_id = p.id
    AND r.number = (SELECT MAX(number) FROM proposal_revisions WHERE proposal_id = p.id)";

pub(in crate::store) fn pending_in_workspace(
    conn: &Connection,
    id: &protocol::model::WorkspaceId,
) -> Result<bool, StoreError> {
    Ok(conn.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM {PROPOSAL_WITH_NEWEST}
                 WHERE p.workspace_id=? AND p.withdrawn IS NULL AND r.response IS NULL)"
        ),
        [id.as_str()],
        super::super::OneValue::read,
    )?)
}

/// One written in a form this build can't read, by a newer one, is still a response, so the revision isn't taken for
/// waiting, and answered again over it.
fn response_at(row: &Row<'_>, column: Column) -> rusqlite::Result<Option<Response>> {
    Ok(row.at::<Option<String>>(column)?.map(|json| serde_json::from_str(&json).unwrap_or(Response::Unknown)))
}

/// A newer build's fields that this one doesn't know are left out.
fn proposed_at(row: &Row<'_>, column: Column) -> rusqlite::Result<Proposed> {
    json_at(row, column)?
        .ok_or_else(|| rusqlite::Error::InvalidColumnType(column.index(), column.name().into(), Type::Text))
}

fn revision_from_row(row: &Row<'_>, c: RevisionColumns) -> rusqlite::Result<ProposalRevision> {
    let proposed = proposed_at(row, c.proposed)?;
    Ok(ProposalRevision {
        number: RevisionNumber(row.at(c.number)?),
        call: row.at::<Option<String>>(c.call)?.map(Into::into),
        proposed,
        made_at_ms: row.at(c.made_at_ms)?,
        response: response_at(row, c.response)?,
        images: json_at(row, c.images)?.unwrap_or_default(),
        changed: row.at::<Option<String>>(c.changed)?.unwrap_or_default(),
    })
}

pub(super) fn proposal_columns() -> String {
    format!("{}, {}", ProposalColumns::LIST, RevisionColumns::LIST)
}

/// Reads a proposal from `row`, without the summary of each, which [`with_summaries`] adds.
pub(super) fn proposal_from_row(row: &Row<'_>) -> rusqlite::Result<Proposal> {
    let c = ProposalColumns::at(0);
    Ok(Proposal {
        id: row.at::<String>(c.id)?.into(),
        workspace_id: row.at::<String>(c.workspace_id)?.into(),
        session_id: row.at::<String>(c.session_id)?.into(),
        current: revision_from_row(row, RevisionColumns::at(ProposalColumns::COUNT))?,
        revisions: Vec::new(),
        withdrawn: json_at(row, c.withdrawn)?,
        created_at_ms: row.at(c.created_at_ms)?,
        rev: rev_of(row, c.rev)?,
    })
}

pub(super) fn with_summaries(conn: &Connection, mut proposal: Proposal) -> Result<Proposal, StoreError> {
    proposal.revisions = conn
        .prepare_cached(&format!(
            "SELECT {} FROM proposal_revisions WHERE proposal_id = ? ORDER BY number",
            SummaryColumns::LIST
        ))?
        .query_map([proposal.id.as_str()], summary_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(proposal)
}

/// What the agent wrote, up to 128 KiB a revision, is read only for one the person chose in, so a record stays cheap to
/// read however often its proposal went another round.
fn summary_from_row(row: &Row<'_>) -> rusqlite::Result<RevisionSummary> {
    let c = SummaryColumns::at(0);
    let response = response_at(row, c.response)?;
    let proposed = match &response {
        Some(Response::Chose(_) | Response::Replied(_)) => Some(proposed_at(row, c.proposed)?),
        Some(Response::AnotherRound(_) | Response::Unknown) | None => None,
    };
    Ok(RevisionSummary {
        number: RevisionNumber(row.at(c.number)?),
        call: row.at::<Option<String>>(c.call)?.map(Into::into),
        made_at_ms: row.at(c.made_at_ms)?,
        response: response.map(|response| response.summary(proposed.as_ref())),
    })
}

/// A delivered answer names the revision the person read, even after another round.
pub(in crate::store) fn answered_revision(
    conn: &Connection,
    session: &protocol::model::SessionId,
    id: &ProposalId,
    revision: RevisionNumber,
) -> rusqlite::Result<Option<ProposalRevision>> {
    conn.prepare_cached(&format!(
        "SELECT {} FROM proposal_revisions r JOIN proposals p ON p.id = r.proposal_id
         WHERE p.session_id = ? AND r.proposal_id = ? AND r.number = ? AND r.response IS NOT NULL",
        RevisionColumns::LIST
    ))?
    .query_row(rusqlite::params![session.as_str(), id.as_str(), revision.0], |row| {
        revision_from_row(row, RevisionColumns::at(0))
    })
    .optional()
}

pub(super) fn newest(conn: &Connection, id: &ProposalId) -> rusqlite::Result<Option<Proposal>> {
    conn.query_row(
        &format!("SELECT {} FROM {PROPOSAL_WITH_NEWEST} WHERE p.id = ?", proposal_columns()),
        [id.as_str()],
        proposal_from_row,
    )
    .optional()
}

pub(super) fn proposal_on(conn: &Connection, id: &ProposalId) -> Result<Proposal, StoreError> {
    let proposal = newest(conn, id)?.ok_or_else(|| StoreError::NotFound { kind: "proposal", id: id.to_string() })?;
    with_summaries(conn, proposal)
}

columns! {
    struct Reference { session_id = "p.session_id", rev = "p.rev", number = "r.number" }
}

impl Store {
    /// Read the revision and its answer together. Only the proposing chat can look back at a missed reply.
    /// It stays separate from the answer so the proposal still waits for a decision.
    pub(crate) fn proposal_for_agent(
        &self,
        reader: &SessionId,
        ReadProposal { id, revision }: ReadProposal,
    ) -> Result<(ProposalRecord, Option<Response>), StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        let proposal = proposal_on(&tx, &id)?;
        let number = revision.unwrap_or(proposal.current.number);
        let revision = if number == proposal.current.number {
            None
        } else {
            let earlier = tx
                .prepare_cached(&format!(
                    "SELECT {} FROM proposal_revisions r WHERE proposal_id = ? AND number = ?",
                    RevisionColumns::LIST
                ))?
                .query_row(rusqlite::params![id.as_str(), number.0], |row| {
                    revision_from_row(row, RevisionColumns::at(0))
                })
                .optional()?
                .ok_or_else(|| StoreError::NotFound { kind: "proposal revision", id: format!("{id} {number}") })?;
            Some(Box::new(earlier))
        };
        let selected = revision.as_deref().unwrap_or(&proposal.current);
        let missed = if reader == &proposal.session_id && selected.response.is_none() {
            let json: Option<String> = tx.query_row(
                "SELECT undelivered_response FROM proposal_revisions WHERE proposal_id = ? AND number = ?",
                rusqlite::params![id.as_str(), number.0],
                super::super::OneValue::read,
            )?;
            json.map(|value| serde_json::from_str(&value).unwrap_or(Response::Unknown))
        } else {
            None
        };
        tx.commit()?;
        Ok((ProposalRecord { proposal, revision }, missed))
    }

    /// Keep the origin, newest number and record version in the same snapshot as the full answers.
    pub(crate) fn read_revisions(
        &self,
        requested: &ProposalRef,
        from: RevisionNumber,
        limit: u32,
    ) -> Result<RevisionsOutcome, StoreError> {
        let id = &requested.id;
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        let Some((proposal, session_id)) = tx
            .query_row(
                &format!("SELECT {} FROM {PROPOSAL_WITH_NEWEST} WHERE p.id = ?", Reference::LIST),
                [id.as_str()],
                |row| {
                    let c = Reference::at(0);
                    let at = ProposalRef {
                        id: id.clone(),
                        number: RevisionNumber(row.at(c.number)?),
                        rev: rev_of(row, c.rev)?,
                    };
                    Ok((at, row.at::<String>(c.session_id)?.into()))
                },
            )
            .optional()?
        else {
            return Ok(RevisionsOutcome::Missing);
        };
        if proposal != *requested {
            return Ok(RevisionsOutcome::Changed(proposal));
        }
        let items = tx
            .prepare_cached(&format!(
                "SELECT {} FROM proposal_revisions r WHERE proposal_id = ? AND number >= ? ORDER BY number LIMIT ?",
                RevisionColumns::LIST
            ))?
            .query_map(rusqlite::params![id.as_str(), from.0, limit], |row| {
                revision_from_row(row, RevisionColumns::at(0))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        tx.commit()?;
        let next = items.last().filter(|row| row.number < proposal.number).map(|row| row.number.next());
        Ok(RevisionsOutcome::Found(History { proposal, session_id, items, next }))
    }
}
