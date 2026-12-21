use protocol::client::log::ReadLimit;
use protocol::event::{EventBody, EventClock, EventTiming, SessionEvent};
use protocol::model::{ApprovalId, ClientMessageId, InteractionMode, Place, RunId, Seq, SessionId, SubagentId};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use super::super::approvals::note_approvals;
use super::super::claims::clear_claims;
use super::super::follows::Judged;
use super::super::prompts::note_prompts;
use super::super::sent::{Sent, note_sent};
use super::super::subagents::note_subagents;
use super::super::{
    Appended, ByColumn, Columns, OneValue, Store, StoreError, lock, place_column, place_of, seq_column, seq_of, text_of,
};
use super::change::{SessionChange, TurnEdge, change_session};
use super::rows::{EventColumns, event_in};

impl Appended {
    pub(super) fn already_recorded(event: SessionEvent) -> Self {
        Appended {
            event,
            duplicate: true,
            dequeued: false,
            by_the_person: false,
            account: None,
            untaken: None,
            approvals: None,
            subagents: Vec::new(),
            question: None,
            claims_taken_off: None,
            told: Judged::default(),
            archive: None,
        }
    }
}

/// The agent's events, or those of the subagent `subagent`, from `from` on, and none recorded after `through`, if it's
/// set.
#[derive(Clone, Copy, Debug)]
pub struct Places<'a> {
    pub subagent: Option<&'a SubagentId>,
    pub from: Place,
    pub through: Option<Seq>,
}

/// Whoever decided it, since nobody can send it now.
pub(super) fn clear_decision_draft(
    conn: &Connection,
    session_id: &SessionId,
    body: &EventBody,
) -> Result<(), StoreError> {
    let EventBody::ApprovalResolved { approval_id, .. } = body else { return Ok(()) };
    conn.execute(
        "UPDATE chats SET decision_draft = NULL WHERE id = ?1 AND json_extract(decision_draft, '$.approval_id') = ?2",
        params![session_id.as_str(), approval_id.as_str()],
    )?;
    Ok(())
}

/// When nobody can answer it any more.
pub fn cancelled_approval(approval_id: ApprovalId) -> EventBody {
    EventBody::ApprovalResolved { approval_id, decision: None, by_setting: false }
}

struct Recording<'a> {
    pub(super) ts_ms: i64,
    pub(super) run: Option<RunId>,
    pub(super) body: &'a EventBody,
    pub(super) raw: Option<&'a str>,
    pub(super) client_msg_id: Option<&'a ClientMessageId>,
    pub(super) change: Option<SessionChange>,
}

pub(super) const REROUTES: &str = "SELECT body FROM events WHERE session_id = ?1 AND kind = 'model_rerouted'
     AND seq > (SELECT reply_seq FROM chats WHERE id = ?1) AND run = ?2 ORDER BY seq";

impl Recording<'_> {
    /// Read before the new reply takes the previous one's place. The log keeps reports through a hub restart.
    /// Limiting the read to this run leaves out any from a run interrupted since the previous reply.
    fn body_for_log(&self, tx: &Connection, session_id: &SessionId) -> Result<EventBody, StoreError> {
        let mut body = self.body.clone();
        if let EventBody::UserPrompt { prompt, .. } = &mut body {
            super::super::sessions::capture(tx, session_id, prompt)?;
        }
        let status = self.change.as_ref().and_then(|change| change.status.as_ref());
        if let (Some(run), EventBody::TurnEnded { reroutes, .. }) = (self.run, &mut body)
            && status.is_some_and(|status| matches!(status.turn, TurnEdge::Ends(_)))
        {
            let mut statement = tx.prepare_cached(REROUTES)?;
            let mut rows = statement.query(params![session_id.as_str(), run.get().cast_signed()])?;
            reroutes.clear();
            while let Some(row) = rows.next()? {
                let encoded: String = row.at(OneValue)?;
                if let EventBody::ModelRerouted(route) = serde_json::from_str(&encoded)? {
                    reroutes.push(route);
                }
            }
        }
        Ok(body)
    }
}

fn next_seq(tx: &Connection, session_id: &SessionId) -> Result<Seq, StoreError> {
    let last_seq = tx
        .query_row("SELECT last_seq FROM chats WHERE id = ?", [session_id.as_str()], |row| seq_of(row, OneValue))
        .optional()?;
    let last_seq = last_seq.ok_or_else(|| StoreError::NotFound { kind: "session", id: session_id.to_string() })?;
    Ok(last_seq.next())
}

fn insert_event(
    tx: &Transaction<'_>,
    session_id: &SessionId,
    recording: Recording<'_>,
) -> Result<SessionEvent, StoreError> {
    let recorded = recording.body_for_log(tx, session_id)?;
    let Recording { ts_ms, run, raw, client_msg_id, change, .. } = recording;
    let seq = next_seq(tx, session_id)?;
    let body = &recorded;
    let encoded = super::output::Encoded::new(body)?;
    let subagent = body.subagent();
    let place = last_place(tx, session_id, subagent)?.next();
    let timing = change.as_ref().and_then(|change| change.timing).unwrap_or_else(|| EventTiming::hub(ts_ms));
    // Before the event's row, so it's stamped with the mode it leaves the session in.
    change_session(tx, session_id, seq, ts_ms, change.unwrap_or_default(), body)?;
    let interaction = interaction_of(tx, session_id)?;
    tx.execute(
        "INSERT INTO events (session_id, seq, ts_ms, kind, client_msg_id, run, subagent, place, interaction, body, raw,
                                 occurred_at_ms, worker_clock, replayed, original_bytes)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            session_id.as_str(),
            seq_column(seq),
            ts_ms,
            body.kind(),
            client_msg_id.map(ClientMessageId::as_str),
            run.map(|run| run.get().cast_signed()),
            subagent.map(SubagentId::as_str),
            place_column(place),
            interaction_column(interaction),
            encoded.body,
            raw,
            timing.occurred_at_ms,
            timing.clock == EventClock::Worker,
            timing.replayed,
            encoded.original_bytes,
        ],
    )?;
    encoded.write(tx, session_id, seq)?;
    super::positions::index(tx, session_id, seq, place, subagent, body)?;
    Ok(SessionEvent {
        answered_by: None,
        session_id: session_id.clone(),
        seq,
        ts_ms,
        timing: Some(timing),
        run,
        subagent: subagent.cloned(),
        place,
        interaction,
        body: recorded,
        raw: None,
    })
}

fn append_in(tx: &Transaction<'_>, session_id: &SessionId, recording: Recording<'_>) -> Result<Appended, StoreError> {
    let client_msg_id = recording.client_msg_id;
    let event = insert_event(tx, session_id, recording)?;
    let (seq, ts_ms, run, body) = (event.seq, event.ts_ms, event.run, &event.body);
    let Sent { dequeued, by_the_person, account } = note_sent(tx, session_id, ts_ms, run, body, client_msg_id)?;
    let (untaken, told) = note_prompts(tx, session_id, (seq, ts_ms), body)?;
    let approvals = note_approvals(tx, session_id, seq, body)?;
    let subagents = note_subagents(tx, &event)?;
    let question = super::super::questions::record(tx, &event)?;
    clear_decision_draft(tx, session_id, &event.body)?;
    let claims_taken_off = clear_claims(tx, session_id, run, &event.body)?;
    Ok(Appended {
        event,
        duplicate: false,
        dequeued,
        by_the_person,
        account,
        untaken,
        approvals,
        subagents,
        question,
        claims_taken_off,
        told,
        archive: None,
    })
}

impl Store {
    /// `change` commits with the event, so nobody can see one without the other. A prompt recorded under the ID of one
    /// in the queue comes out of the queue in the same commit, so no prompt is ever both sent and waiting to be. The
    /// event takes the next place among those from its subagent, or from the agent itself, in the same commit, so
    /// there's no gap.
    pub fn append(
        &self,
        session_id: &SessionId,
        run: Option<RunId>,
        body: &EventBody,
        raw: Option<&str>,
        client_msg_id: Option<&ClientMessageId>,
        change: Option<SessionChange>,
    ) -> Result<Appended, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(client_msg_id) = client_msg_id
            && let Some(event) = recorded_with(&tx, session_id, client_msg_id)?
        {
            return Ok(Appended::already_recorded(event));
        }
        if run.is_none() && matches!(body, EventBody::UserPrompt { .. } | EventBody::CompactionAsked { .. }) {
            super::super::queue::check_prompt_target(&tx, session_id)?;
            super::super::archive_after_turn::cancel_for_prompt(&tx, session_id)?;
        }
        let ts_ms = self.clock.now_ms();
        // The switch, its first prompt and the receipt share one commit. Readers follow the log through
        // the prompt's sequence, which also includes this marker.
        if matches!(body, EventBody::UserPrompt { .. })
            && let Some(agent) =
                change.as_ref().and_then(|c| c.fresh.as_ref()).and_then(|fresh| fresh.new_agent.as_ref())
        {
            let marker =
                Recording { ts_ms, run: None, body: &agent.event(), raw: None, client_msg_id: None, change: None };
            insert_event(&tx, session_id, marker)?;
        }
        let news = super::news::Change::of(change.as_ref());
        let archive = super::super::archive_after_turn::Ending::of(change.as_ref(), body);
        let mut appended = append_in(&tx, session_id, Recording { ts_ms, run, body, raw, client_msg_id, change })?;
        news.tell(&tx, &mut appended)?;
        appended.archive = archive.apply(&tx, session_id)?;
        if client_msg_id.is_some() {
            self.commit_rpc(tx, || super::super::Saved::Sent(appended.event.seq))?;
        } else if let EventBody::QuestionAsked { question_id, .. } | EventBody::QuestionWithdrawn { question_id, .. } =
            body
        {
            self.commit_rpc(tx, || super::super::Saved::Question(question_id.clone()))?;
        } else if matches!(body, EventBody::AgentMode { .. } | EventBody::AgentChanged { .. }) {
            self.commit_rpc(tx, || super::super::Saved::Session(session_id.clone()))?;
        } else {
            tx.commit()?;
        }
        Ok(appended)
    }

    /// Appends a request and its answer in one commit, so nobody can see the request waiting.
    pub fn append_answered(
        &self,
        session_id: &SessionId,
        run: Option<RunId>,
        (request, raw): (&EventBody, Option<&str>),
        answer: &EventBody,
        change: SessionChange,
    ) -> Result<[Appended; 2], StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ts_ms = self.clock.now_ms();
        let asked = Recording { ts_ms, run, body: request, raw, client_msg_id: None, change: Some(change) };
        let asked = append_in(&tx, session_id, asked)?;
        let answered = Recording { ts_ms, run: None, body: answer, raw: None, client_msg_id: None, change: None };
        let answered = append_in(&tx, session_id, answered)?;
        tx.commit()?;
        Ok([asked, answered])
    }

    pub fn read_events(
        &self,
        session_id: &SessionId,
        from_seq: Seq,
        limit: u32,
        max_bytes: u64,
        include_raw: bool,
    ) -> Result<Vec<SessionEvent>, StoreError> {
        let conn = lock(&self.reader);
        let raw_column = if include_raw { "raw" } else { "NULL" };
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {}, {raw_column} FROM events WHERE session_id = ? AND seq >= ? ORDER BY seq LIMIT ?",
            EventColumns::ROW
        ))?;
        let rows = statement.query(params![session_id.as_str(), seq_column(from_seq), limit])?;
        let mut events = events_in(&conn, session_id, rows, limit, max_bytes)?;
        super::history::show_agents(&conn, session_id, &mut events)?;
        Ok(events)
    }

    /// Reads the events of one agent or subagent, with the place of the newest from the same agent or subagent,
    /// recorded after `through` or not. Always returns at least one event if any exist there, however large.
    pub fn read_places(
        &self,
        session_id: &SessionId,
        places: Places<'_>,
        limit: u32,
        max_bytes: u64,
        include_raw: bool,
    ) -> Result<(Vec<SessionEvent>, Place), StoreError> {
        let Places { subagent, from, through } = places;
        let mut conn = lock(&self.reader);
        // One transaction, so the newest place is as of the events read, and an event the agent records between the
        // two can't put it past them when nothing else does.
        let tx = conn.transaction()?;
        let raw_column = if include_raw { "raw" } else { "NULL" };
        let mut events = {
            let mut statement = tx.prepare_cached(&format!(
                "SELECT {}, {raw_column} FROM events
                 WHERE session_id = ? AND subagent IS ? AND place >= ? AND seq <= ? ORDER BY place LIMIT ?",
                EventColumns::ROW
            ))?;
            let (from, through) = (place_column(from), through.map_or(i64::MAX, seq_column));
            let rows = statement.query(params![
                session_id.as_str(),
                subagent.map(SubagentId::as_str),
                from,
                through,
                limit
            ])?;
            events_in(&tx, session_id, rows, limit, max_bytes)?
        };
        super::history::show_agents(&tx, session_id, &mut events)?;
        super::goals::show_resolutions(&tx, session_id, &mut events, through)?;
        super::super::questions::show_replies(&tx, session_id, &mut events, through)?;
        let last = last_place(&tx, session_id, subagent)?;
        tx.commit()?;
        Ok((events, last))
    }

    /// A subagent's left out.
    pub fn newest_own_failure(&self, session_id: &SessionId) -> Result<Option<SessionEvent>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&newest_own_failure())?;
        let mut rows = statement.query(params![session_id.as_str()])?;
        let Some(row) = rows.next()? else { return Ok(None) };
        Ok(Some(event_in(&conn, session_id, row)?.0))
    }

    /// Taken before the launch and never handed out again, so a run is unique even if it never records anything.
    pub fn next_run(&self) -> Result<RunId, StoreError> {
        self.bump("run").map(RunId::new)
    }
}

pub(super) fn newest_own_failure() -> String {
    format!(
        "SELECT {}, NULL FROM events
         WHERE session_id = ? AND kind = 'request_failed' AND subagent IS NULL ORDER BY seq DESC LIMIT 1",
        EventColumns::ROW
    )
}

/// The newest event's place, or 0 if there's none.
pub(super) fn last_place(
    conn: &Connection,
    session_id: &SessionId,
    subagent: Option<&SubagentId>,
) -> rusqlite::Result<Place> {
    conn.query_row(
        "SELECT ifnull(max(place), 0) FROM events WHERE session_id = ? AND subagent IS ?",
        params![session_id.as_str(), subagent.map(SubagentId::as_str)],
        |row| place_of(row, OneValue),
    )
}

fn recorded_with(
    tx: &rusqlite::Transaction<'_>,
    session_id: &SessionId,
    client_msg_id: &ClientMessageId,
) -> Result<Option<SessionEvent>, StoreError> {
    let mut statement = tx.prepare_cached(&format!(
        "SELECT {}, NULL FROM events WHERE session_id = ? AND client_msg_id = ?",
        EventColumns::ROW
    ))?;
    let mut rows = statement.query(params![session_id.as_str(), client_msg_id.as_str()])?;
    let Some(row) = rows.next()? else { return Ok(None) };
    Ok(Some(event_in(tx, session_id, row)?.0))
}

/// The session's events in `rows`, as far as a read of `limit` of them and `max_bytes` goes, as [`ReadLimit::cut`]
/// says.
fn events_in(
    conn: &Connection,
    session_id: &SessionId,
    rows: rusqlite::Rows<'_>,
    limit: u32,
    max_bytes: u64,
) -> Result<Vec<SessionEvent>, StoreError> {
    ReadLimit { events: limit, bytes: max_bytes }.cut(rows.and_then(|row| event_in(conn, session_id, row)))
}

pub(super) fn interaction_of(tx: &Connection, session_id: &SessionId) -> Result<InteractionMode, StoreError> {
    let on: bool =
        tx.query_row("SELECT conversation IS NOT NULL FROM chats WHERE id = ?", [session_id.as_str()], OneValue::read)?;
    Ok(if on { InteractionMode::Conversation } else { InteractionMode::Typing })
}

/// NULL for typing, as in every event from before it was recorded.
pub(super) fn interaction_column(mode: InteractionMode) -> Option<String> {
    (!mode.is_typing()).then(|| text_of(&mode))
}
