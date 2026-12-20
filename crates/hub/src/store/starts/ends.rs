//! Each way a start's follow ends, but the person's Stop, which `FollowNews::of_end` tells as any follow's, is told in
//! the commit that records it. Each finds the follow open, so one that has ended, as after the person's Stop, tells
//! nothing again. An end that keeps the prompt from ever being sent clears what the start would send, and lets go of
//! its files, even of a follow that has ended, since the workspace is made and the prompt sent whether or not the agent
//! still follows them.

use protocol::model::{
    Follow, FollowEnd, FollowEnded, FollowId, FollowNews, PromptDrop, Seq, SessionId, Workspace, WorkspaceId,
};
use rusqlite::{Connection, OptionalExtension, params};

use super::super::follows::{Judged, Told, open_follows_on, tell_on};
use super::super::queue::take_out_on;
use super::super::reading::session_on;
use super::super::workspaces::workspace_on;
use super::super::{OneValue, Store, StoreError, lock, seq_column, text_of};
use super::files::{FilesLetGo, let_go_of_taken_out_on};
use super::pending::{PendingStart, follow_of, pending_on, prompt_id, set_pending_on};

/// The agent of `session` took `prompt`, or with `taken` false, it was dropped, which ends the follow of the start it
/// was sent for, if it was a start's.
pub(in crate::store) fn prompt_settled_on(
    conn: &Connection,
    session: &SessionId,
    prompt: Seq,
    taken: bool,
    at_ms: i64,
) -> Result<Judged, StoreError> {
    let sent_as: Option<Option<String>> = conn
        .query_row(
            "SELECT client_msg_id FROM events WHERE session_id = ? AND seq = ?",
            params![session.as_str(), seq_column(prompt)],
            OneValue::read,
        )
        .optional()?;
    let Some(follow) = sent_as.flatten().as_deref().and_then(follow_of) else { return Ok(Judged::default()) };
    let workspace = workspace_of(conn, session)?;
    let Some(open) = open_start_on(conn, &workspace)?.filter(|(open, _)| open.id == follow) else {
        return Ok(Judged::default());
    };
    let session = session.clone();
    if !taken {
        return end_on(conn, open, dropped(workspace, Some(session), PromptDrop::NotTaken), at_ms);
    }
    let setup = workspace_on(conn, &workspace)?.setup;
    end_on(
        conn,
        open,
        (FollowEnd::PromptTaken, FollowNews::PromptTaken { chat_follow_id: None, workspace, session, setup }),
        at_ms,
    )
}

/// The person took the prompt `client_msg_id` out of `session`'s queue, which ends the follow of the start it was
/// queued for, if it was a start's.
pub(in crate::store) fn prompt_removed_on(
    conn: &Connection,
    session: &SessionId,
    client_msg_id: &str,
    at_ms: i64,
) -> Result<Judged, StoreError> {
    let Some(follow) = follow_of(client_msg_id) else { return Ok(Judged::default()) };
    let workspace = workspace_of(conn, session)?;
    let Some(open) = open_start_on(conn, &workspace)?.filter(|(open, _)| open.id == follow) else {
        return Ok(Judged::default());
    };
    end_on(conn, open, dropped(workspace, Some(session.clone()), PromptDrop::Removed), at_ms)
}

/// The workspace was archived, which ends the follow of its start, and clears what the start would send, so restoring
/// it sends nothing. One that ends takes its prompt out of its chat's queue too, which this returns the chat of.
pub(in crate::store) fn archived_on(
    conn: &Connection,
    workspace: &WorkspaceId,
    at_ms: i64,
) -> Result<Judged, StoreError> {
    let (pending, mut files) = clear_on(conn, workspace)?;
    let Some(open) = open_start_on(conn, workspace)? else { return Ok(Judged { files, ..Judged::default() }) };
    let session = started_chat_on(conn, workspace, pending.as_ref(), &open.0.id)?;
    let mut unqueued = None;
    if let Some(session) = &session
        && let Some(taken) = unqueue_on(conn, session, &open.0.id)?
    {
        files.extend(taken);
        unqueued = Some(session_on(conn, session)?.session);
    }
    let mut told = end_on(conn, open, dropped(workspace.clone(), session, PromptDrop::Archived), at_ms)?;
    told.unqueued.extend(unqueued);
    told.files = files;
    Ok(told)
}

/// The person closed `session`, or deleted it unused, which ends the follow of the start that made it, and clears what
/// the start would send it. One that ends takes its prompt out of the chat's queue too, which the caller announces as
/// it announces the chat closed.
pub(in crate::store) fn chat_closed_on(
    conn: &Connection,
    session: &SessionId,
    at_ms: i64,
) -> Result<Judged, StoreError> {
    let workspace = workspace_of(conn, session)?;
    let pending = pending_on(conn, &workspace)?;
    let mut files = FilesLetGo::default();
    if let Some(start) = pending.as_ref().filter(|pending| pending.session.as_ref() == Some(session)) {
        set_pending_on(conn, &workspace, None)?;
        files = FilesLetGo::of_cleared(&workspace, start);
    }
    let Some(open) = open_start_on(conn, &workspace)? else { return Ok(Judged { files, ..Judged::default() }) };
    if started_chat_on(conn, &workspace, pending.as_ref(), &open.0.id)?.as_ref() != Some(session) {
        return Ok(Judged { files, ..Judged::default() });
    }
    files.extend(unqueue_on(conn, session, &open.0.id)?.unwrap_or_default());
    let mut told = end_on(conn, open, dropped(workspace, Some(session.clone()), PromptDrop::ChatClosed), at_ms)?;
    told.files = files;
    Ok(told)
}

/// Making `workspace` failed for `why`, and its row, as read in the same commit, is about to go, which ends the follow
/// of its start.
pub(in crate::store) fn not_made_on(
    conn: &Connection,
    workspace: &Workspace,
    why: &str,
    at_ms: i64,
) -> Result<Judged, StoreError> {
    let (_, files) = clear_on(conn, &workspace.id)?;
    let Some(open) = open_start_on(conn, &workspace.id)? else { return Ok(Judged { files, ..Judged::default() }) };
    let news = FollowNews::NotMade { workspace: workspace.id.clone(), name: workspace.name.clone(), why: why.into() };
    let mut told = end_on(conn, open, (FollowEnd::NotMade, news), at_ms)?;
    told.files = files;
    Ok(told)
}

/// The hub stopped while making `workspace`, whose row the next is about to delete, which ends the follow of its start.
pub(in crate::store) fn cut_off_on(conn: &Connection, workspace: &Workspace, at_ms: i64) -> Result<Judged, StoreError> {
    let Some(open) = open_start_on(conn, &workspace.id)? else { return Ok(Judged::default()) };
    let news = FollowNews::CutOff { workspace: workspace.id.clone(), name: workspace.name.clone() };
    end_on(conn, open, (FollowEnd::NotMade, news), at_ms)
}

impl Store {
    /// The workspace an agent started is ready, but its chat couldn't be recorded or given the prompt, for `why`, which
    /// ends the follow of its start, and clears what the start would send.
    pub fn chat_not_started(&self, workspace: &WorkspaceId, why: &str) -> Result<Judged, StoreError> {
        let news =
            FollowNews::ChatNotStarted { chat_follow_id: None, workspace: workspace.clone(), why: why.to_string() };
        self.start_given_up(workspace, news)
    }

    /// The chat `session` that the start of `workspace` made couldn't be given the model, effort or mode the agent
    /// asked for, for `why`, so its prompt isn't sent, which ends the follow of its start, and clears what the start
    /// would send. The chat stays.
    pub fn start_settings_refused(
        &self,
        workspace: &WorkspaceId,
        session: &SessionId,
        why: &str,
    ) -> Result<Judged, StoreError> {
        let news = FollowNews::SettingsRefused {
            chat_follow_id: None,
            workspace: workspace.clone(),
            session: session.clone(),
            why: why.to_string(),
        };
        self.start_given_up(workspace, news)
    }

    /// Clears what the start of `workspace` would send, and ends its follow, if it's open, telling `news`.
    fn start_given_up(&self, workspace: &WorkspaceId, news: FollowNews) -> Result<Judged, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let (_, files) = clear_on(&tx, workspace)?;
        let mut told = match open_start_on(&tx, workspace)? {
            Some(open) => end_on(&tx, open, (FollowEnd::PromptNotTaken, news), self.clock.now_ms())?,
            None => Judged::default(),
        };
        tx.commit()?;
        told.files = files;
        Ok(told)
    }
}

/// Clears what the start of `workspace` would send, if it has one, and returns it, with the files it kept.
fn clear_on(conn: &Connection, workspace: &WorkspaceId) -> Result<(Option<PendingStart>, FilesLetGo), StoreError> {
    let Some(start) = pending_on(conn, workspace)? else { return Ok((None, FilesLetGo::default())) };
    set_pending_on(conn, workspace, None)?;
    let files = FilesLetGo::of_cleared(workspace, &start);
    Ok((Some(start), files))
}

/// The open follow of `workspace`'s start, with what it has told.
fn open_start_on(conn: &Connection, workspace: &WorkspaceId) -> Result<Option<(Follow, Told)>, StoreError> {
    Ok(open_follows_on(conn, "kind = 'start' AND followed = ?", [workspace.as_str()])?.into_iter().next())
}

/// The chat the prompt of the start `follow` follows goes to: the one its pending start names, or once it's queued,
/// the one whose queue or log has it. `None` before its chat is recorded.
fn started_chat_on(
    conn: &Connection,
    workspace: &WorkspaceId,
    pending: Option<&PendingStart>,
    follow: &FollowId,
) -> Result<Option<SessionId>, StoreError> {
    if let Some(pending) = pending.filter(|pending| pending.follow == *follow) {
        return Ok(pending.session.clone());
    }
    let holding = conn
        .query_row(
            "SELECT id FROM sessions WHERE workspace_id = ?1 AND (
                 EXISTS (SELECT 1 FROM events WHERE session_id = sessions.id AND client_msg_id = ?2)
                 OR EXISTS (SELECT 1 FROM json_each(queued) WHERE json_extract(value, '$.client_msg_id') = ?2))",
            params![workspace.as_str(), prompt_id(follow).as_str()],
            OneValue::read::<String>,
        )
        .optional()?;
    Ok(holding.map(SessionId::from))
}

/// Takes the prompt of the start `follow` out of `session`'s queue, if it's there, so nothing sends it once its agent
/// has heard it never arrived, and lets go of its files. `None` if it wasn't there.
fn unqueue_on(conn: &Connection, session: &SessionId, follow: &FollowId) -> Result<Option<FilesLetGo>, StoreError> {
    let Some(taken) = take_out_on(conn, session, &prompt_id(follow))? else { return Ok(None) };
    let_go_of_taken_out_on(conn, session, &taken).map(Some)
}

fn workspace_of(conn: &Connection, session: &SessionId) -> Result<WorkspaceId, StoreError> {
    let query = "SELECT workspace_id FROM sessions WHERE id = ?";
    let workspace = conn.query_row(query, [session.as_str()], OneValue::read::<String>).optional()?;
    workspace.map(WorkspaceId::from).ok_or_else(|| StoreError::NotFound { kind: "session", id: session.to_string() })
}

fn dropped(workspace: WorkspaceId, session: Option<SessionId>, why: PromptDrop) -> (FollowEnd, FollowNews) {
    (FollowEnd::PromptNotTaken, FollowNews::PromptDropped { chat_follow_id: None, workspace, session, why })
}

/// Ends `open` as `how` says, telling `news` through its chat's queue, on `conn`.
fn end_on(
    conn: &Connection,
    (mut follow, mut told): (Follow, Told),
    (how, mut news): (FollowEnd, FollowNews),
    at_ms: i64,
) -> Result<Judged, StoreError> {
    if let FollowNews::PromptTaken { chat_follow_id, .. }
    | FollowNews::PromptDropped { chat_follow_id, .. }
    | FollowNews::ChatNotStarted { chat_follow_id, .. }
    | FollowNews::SettingsRefused { chat_follow_id, .. } = &mut news
    {
        chat_follow_id.clone_from(&told.chat_follow_id);
    }
    follow.ended = Some(FollowEnded { at_ms, how });
    let end = "UPDATE follows SET ended_at_ms = ?, ended = ? WHERE id = ?";
    conn.prepare_cached(end)?.execute(params![at_ms, text_of(&how), follow.id.as_str()])?;
    let chats = if tell_on(conn, &follow, &mut told, vec![news])? {
        vec![session_on(conn, &follow.session_id)?.session]
    } else {
        Vec::new()
    };
    Ok(Judged { changed: vec![follow], chats, ..Judged::default() })
}
