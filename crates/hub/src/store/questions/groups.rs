use protocol::capability::asking::QuestionAnswer;
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{
    ApprovalId, ChatQuestion, ClientMessageId, OpenQuestion, QuestionReply, Rev, RunId, SentQuestionReply, Seq,
    SessionId, SettledAt, Settlement,
};
use protocol::prompt::{Prompt, PromptFrom};
use rusqlite::{Connection, OptionalExtension, params};

use super::super::events::insert_scheduled;
use super::super::follows::asked_on;
use super::super::queue::check_prompt_target;
use super::super::scheduling::{Commit, Schedule, submit_in};
use super::super::{
    Columns, OneValue, Saved, Store, StoreError, columns, current_rev, json_at, lock, place_of, required_json_at,
    rev_of, seq_column, seq_of, text_at,
};
use crate::scheduling::{Ended, SavedSession, Submission, Timing};

columns! {
    struct Pending { question_id, asked, place, questions, draft, rev }
}

pub(in super::super) fn open_questions(conn: &Connection, id: &SessionId) -> Result<Vec<OpenQuestion>, StoreError> {
    pending(conn, id, None)
}

fn pending(conn: &Connection, id: &SessionId, only: Option<&ApprovalId>) -> Result<Vec<OpenQuestion>, StoreError> {
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {} FROM (
            SELECT q.question_id, q.asked, e.place, json_extract(e.body, '$.questions') AS questions, q.draft, q.rev
            FROM chat_questions q JOIN events e ON e.session_id = q.session_id AND e.seq = q.asked
            WHERE q.session_id = ?1 AND (q.replied IS NULL OR q.dropped) AND (?2 IS NULL OR q.question_id = ?2)
        ) ORDER BY asked",
        Pending::LIST
    ))?;
    let c = Pending::at(0);
    let rows = statement.query_map(params![id.as_str(), only.map(ApprovalId::as_str)], |row| {
        Ok(OpenQuestion {
            session_id: id.clone(),
            question_id: text_at(row, c.question_id)?,
            seq: seq_of(row, c.asked)?,
            place: place_of(row, c.place)?,
            questions: required_json_at(row, c.questions)?,
            draft: json_at(row, c.draft)?.unwrap_or_default(),
            rev: rev_of(row, c.rev)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn group(conn: &Connection, id: &SessionId, question: &ApprovalId) -> Result<OpenQuestion, StoreError> {
    pending(conn, id, Some(question))?
        .pop()
        .ok_or_else(|| StoreError::NotFound { kind: "open question", id: question.to_string() })
}

pub(crate) enum QuestionChange {
    Opened(Box<OpenQuestion>),
    Closed { question_id: ApprovalId, rev: Rev },
}

pub(in super::super) fn record(tx: &Connection, event: &SessionEvent) -> Result<Option<QuestionChange>, StoreError> {
    let id = &event.session_id;
    if let EventBody::QuestionAsked { question_id, questions, .. } = &event.body {
        check_prompt_target(tx, id)?;
        ChatQuestion::check_group(questions).map_err(StoreError::Question)?;
        tx.execute(
            "INSERT INTO chat_questions (session_id, question_id, asked) VALUES (?, ?, ?)",
            params![id.as_str(), question_id.as_str(), seq_column(event.seq)],
        )?;
        return Ok(Some(QuestionChange::Opened(Box::new(group(tx, id, question_id)?))));
    }
    if let EventBody::QuestionWithdrawn { question_id, .. } = &event.body {
        accepting(tx, id, question_id)?;
    }
    if let EventBody::UserPrompt { from: PromptFrom::QuestionReply { question_id, asked, .. }, .. }
    | EventBody::QuestionWithdrawn { question_id, asked, .. } = &event.body
    {
        // The index points to the event that closed the card. Only a reply prompt can be dropped.
        let changed = tx.execute(
            "UPDATE chat_questions SET replied = ?, dropped = 0, draft = NULL
            WHERE session_id = ? AND question_id = ? AND asked = ? AND (replied IS NULL OR dropped)",
            params![seq_column(event.seq), id.as_str(), question_id.as_str(), seq_column(*asked)],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound { kind: "open question", id: question_id.to_string() });
        }
        return Ok(Some(QuestionChange::Closed { question_id: question_id.clone(), rev: current_rev(tx)? }));
    }
    let Some((prompt, at)) = SettledAt::of(event) else { return Ok(None) };
    let dropped = at.how == Some(Settlement::Dropped);
    // Late intake can reverse a drop until another answer is queued. A second drop mustn't undo edits.
    let changed = tx
        .prepare_cached(
            "UPDATE chat_questions SET dropped = ?3, draft_typed_at_ms = ?4,
                draft = CASE WHEN ?3 THEN (
                    SELECT json_extract(e.body, '$.from.reply.answers') FROM events e
                    JOIN chats s ON s.id = e.session_id
                    WHERE e.session_id = ?1 AND e.seq = ?2 AND s.closed_at_ms IS NULL
                ) END
             WHERE session_id = ?1 AND replied = ?2 AND dropped <> ?3
             AND EXISTS (SELECT 1 FROM events WHERE session_id = ?1 AND seq = ?2 AND kind = 'user_prompt')
             RETURNING question_id",
        )?
        .query_row(params![id.as_str(), seq_column(prompt), dropped, event.ts_ms], OneValue::read::<String>)
        .optional()?;
    let Some(question_id) = changed.map(ApprovalId::from) else { return Ok(None) };
    if dropped {
        Ok(Some(QuestionChange::Opened(Box::new(group(tx, id, &question_id)?))))
    } else {
        Ok(Some(QuestionChange::Closed { question_id, rev: current_rev(tx)? }))
    }
}

pub(in super::super) fn show_replies(
    conn: &Connection,
    id: &SessionId,
    events: &mut [SessionEvent],
    through: Option<Seq>,
) -> Result<(), StoreError> {
    columns! { struct Sent { seq = "e.seq", body = "e.body" } }
    let c = Sent::at(0);
    for event in events {
        let EventBody::QuestionAsked { question_id, reply, withdrawn, .. } = &mut event.body else { continue };
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM chat_questions q JOIN events e ON e.session_id = q.session_id AND e.seq = q.replied
            WHERE q.session_id = ? AND q.question_id = ? AND q.replied <= ?",
            Sent::LIST
        ))?;
        let mut rows =
            statement.query(params![id.as_str(), question_id.as_str(), through.map_or(i64::MAX, seq_column)])?;
        let Some(row) = rows.next()? else { continue };
        let outcome = required_json_at(row, c.body)?;
        if let EventBody::QuestionWithdrawn { why, .. } = outcome {
            *withdrawn = Some(why);
        } else if let EventBody::UserPrompt { from: PromptFrom::QuestionReply { reply: sent, .. }, .. } = outcome {
            *reply = Some(Box::new(SentQuestionReply { prompt: seq_of(row, c.seq)?, reply: *sent }));
        }
    }
    Ok(())
}

fn accepting(tx: &Connection, id: &SessionId, question: &ApprovalId) -> Result<OpenQuestion, StoreError> {
    check_prompt_target(tx, id)?;
    let answered = "SELECT EXISTS (SELECT 1 FROM chat_questions q
        JOIN events e ON e.session_id = q.session_id AND e.seq = q.replied
        WHERE q.session_id = ? AND q.question_id = ? AND NOT q.dropped AND e.kind = 'user_prompt')";
    if tx.prepare_cached(answered)?.query_row([id.as_str(), question.as_str()], OneValue::read)? {
        return Err(StoreError::QuestionAnswered);
    }
    group(tx, id, question)
}

impl Store {
    pub(crate) fn open_questions(&self, id: &SessionId) -> Result<Vec<OpenQuestion>, StoreError> {
        open_questions(&lock(&self.reader), id)
    }

    pub(crate) fn open_question(&self, id: &SessionId, question: &ApprovalId) -> Result<OpenQuestion, StoreError> {
        group(&lock(&self.reader), id, question)
    }

    pub(crate) fn draft_question(
        &self,
        id: &SessionId,
        question: &ApprovalId,
        draft: &[QuestionAnswer],
        typed_at_ms: i64,
    ) -> Result<OpenQuestion, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let open = accepting(&tx, id, question)?;
        ChatQuestion::check_draft(&open.questions, draft)?;
        let saved = (!draft.is_empty()).then(|| serde_json::to_string(draft)).transpose()?;
        let typed = typed_at_ms.min(self.clock.now_ms());
        let current = tx.execute(
            "UPDATE chat_questions SET draft = ?1, draft_typed_at_ms = ?4
             WHERE session_id = ?2 AND question_id = ?3 AND (draft_typed_at_ms IS NULL OR draft_typed_at_ms <= ?4)",
            params![saved, id.as_str(), question.as_str(), typed],
        )?;
        if current == 0 && open.draft != draft {
            return Err(StoreError::TypedEarlier);
        }
        let changed = group(&tx, id, question)?;
        self.commit_rpc(tx, || Saved::Question(question.clone()))?;
        Ok(changed)
    }

    /// Sends the answer to the agent, which closes the question, in one commit.
    pub(crate) fn reply_to_question(
        &self,
        chat: &mut Schedule,
        question: &ApprovalId,
        reply: QuestionReply,
        message: ClientMessageId,
        told: impl FnOnce(&OpenQuestion, &QuestionReply) -> String,
    ) -> Result<(), StoreError> {
        chat.change(self, |tx, id, now, saved| {
            let open = accepting(tx, id, question)?;
            ChatQuestion::check_answers(&open.questions, &reply.answers)?;
            let prompt = Prompt::new(told(&open, &reply));
            let from = PromptFrom::QuestionReply {
                question_id: question.clone(),
                asked: open.seq,
                asked_at: open.place,
                reply: Box::new(reply),
            };
            submit_in(tx, id, now, saved, &Submission::new(message, prompt, from, Timing::Now))?;
            tx.receipt(Saved::Question(question.clone()));
            Ok(())
        })
    }

    /// Asks the person `questions`, as the agent of `run` does.
    pub(crate) fn ask_question(
        &self,
        chat: &mut Schedule,
        run: RunId,
        question_id: ApprovalId,
        questions: Vec<ChatQuestion>,
    ) -> Result<(), StoreError> {
        chat.change(self, |tx, id, now, saved| {
            let body = EventBody::QuestionAsked { question_id, questions, reply: None, withdrawn: None };
            log_from(tx, id, now, saved, run, &body)?;
            tx.told(asked_on(tx, id, now, &body)?);
            if let EventBody::QuestionAsked { question_id, .. } = body {
                tx.receipt(Saved::Question(question_id));
            }
            Ok(())
        })
    }

    pub(crate) fn withdraw_question(
        &self,
        chat: &mut Schedule,
        run: RunId,
        question_id: ApprovalId,
        why: String,
    ) -> Result<(), StoreError> {
        chat.change(self, |tx, id, now, saved| {
            let asked = accepting(tx, id, &question_id)?.seq;
            tx.receipt(Saved::Question(question_id.clone()));
            log_from(tx, id, now, saved, run, &EventBody::QuestionWithdrawn { question_id, asked, why })
        })
    }
}

/// Only the chat's own agent asks, while it's running and hears the answer as a prompt.
fn log_from(
    tx: &Commit<'_>,
    id: &SessionId,
    now: i64,
    saved: &SavedSession,
    run: RunId,
    body: &EventBody,
) -> Result<(), StoreError> {
    let current = saved.execution.as_ref().and_then(|execution| execution.run.as_ref());
    let asks = current.filter(|current| current.id == run && saved.ended != Some(Ended::Run)).is_some_and(|current| {
        current.capabilities.as_ref().is_some_and(|capabilities| capabilities.asking.chat_questions.is_some())
    });
    if !asks {
        return Err(StoreError::NotAsking);
    }
    insert_scheduled(tx, id, now, Some(run), body, None)?;
    Ok(())
}
