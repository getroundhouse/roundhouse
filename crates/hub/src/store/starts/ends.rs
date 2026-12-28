//! Each outcome of a start is told in the commit that records it. Each looks for the follow
//! open, so one that has ended tells nothing again. An end that keeps the prompt from ever being sent clears what the
//! start would send, and lets go of its files, even of a follow that has ended, since the workspace is made and the
//! prompt sent whether or not the agent still follows them.

use protocol::model::{
    ClientMessageId, Follow, FollowEnd, FollowEnded, FollowNews, PromptDrop, SessionId, Workspace, WorkspaceId,
};
use rusqlite::{Connection, OptionalExtension, Transaction};

use super::super::follows::{Judged, Told, open_follows_on};
use super::super::workspaces::workspace_on;
use super::super::{OneValue, Store, StoreError, lock};
use super::files::FilesLetGo;
use super::pending::{PendingStart, follow_of, pending_on, set_pending_on};

/// How the prompt a start sent ended.
#[derive(Clone, Copy)]
pub(in crate::store) enum StartEnded {
    Taken,
    Dropped(PromptDrop),
}

/// The prompt `prompt` of `chat` ended, which ends the follow of the start it was sent for, if it was a start's.
pub(in crate::store) fn prompt_ended_on(
    tx: &Transaction<'_>,
    chat: &SessionId,
    prompt: &ClientMessageId,
    ended: StartEnded,
    at_ms: i64,
) -> Result<Judged, StoreError> {
    let Some(follow) = follow_of(prompt.as_str()) else { return Ok(Judged::default()) };
    let workspace = workspace_of(tx, chat)?;
    let Some(open) = open_start_on(tx, &workspace)?.filter(|(open, _)| open.id == follow) else {
        return Ok(Judged::default());
    };
    let session = chat.clone();
    let (how, news) = match ended {
        StartEnded::Taken => {
            let setup = workspace_on(tx, &workspace)?.setup;
            (FollowEnd::PromptTaken, FollowNews::PromptTaken { chat_follow_id: None, workspace, session, setup })
        }
        StartEnded::Dropped(why) => dropped(workspace, Some(session), why),
    };
    end_on(tx, open, (how, news), at_ms)
}

/// The workspace was archived, which clears what its start had yet to send, so restoring it sends nothing, and ends the
/// follow of the start. A prompt it had sent was withdrawn as its chat stopped, which ended the follow then.
pub(in crate::store) fn archived_on(
    tx: &Transaction<'_>,
    workspace: &WorkspaceId,
    at_ms: i64,
) -> Result<Judged, StoreError> {
    let (pending, files) = clear_on(tx, workspace)?;
    // One already sent has said how it ended, unless its worker went without saying.
    let why = if pending.is_some() { PromptDrop::Archived } else { PromptDrop::Unconfirmed };
    let session = pending.and_then(|start| start.session);
    unsent_on(tx, workspace, dropped(workspace.clone(), session, why), files, at_ms)
}

/// The person closed `session`, or deleted it unused, which clears what a start had yet to send it, and ends the follow
/// of that start.
pub(in crate::store) fn chat_closed_on(
    tx: &Transaction<'_>,
    session: &SessionId,
    at_ms: i64,
) -> Result<Judged, StoreError> {
    let workspace = workspace_of(tx, session)?;
    if pending_on(tx, &workspace)?.is_none_or(|start| start.session.as_ref() != Some(session)) {
        return Ok(Judged::default());
    }
    let (_, files) = clear_on(tx, &workspace)?;
    let news = dropped(workspace.clone(), Some(session.clone()), PromptDrop::ChatClosed);
    unsent_on(tx, &workspace, news, files, at_ms)
}

/// Making `workspace` failed for `why`, and its row, as read in the same commit, is about to go, which ends the follow
/// of its start.
pub(in crate::store) fn not_made_on(
    tx: &Transaction<'_>,
    workspace: &Workspace,
    why: &str,
    at_ms: i64,
) -> Result<Judged, StoreError> {
    let (_, files) = clear_on(tx, &workspace.id)?;
    let news = FollowNews::NotMade { workspace: workspace.id.clone(), name: workspace.name.clone(), why: why.into() };
    unsent_on(tx, &workspace.id, (FollowEnd::NotMade, news), files, at_ms)
}

/// The hub stopped while making `workspace`, whose row the next is about to delete, which ends the follow of its start.
pub(in crate::store) fn cut_off_on(
    tx: &Transaction<'_>,
    workspace: &Workspace,
    at_ms: i64,
) -> Result<Judged, StoreError> {
    let news = FollowNews::CutOff { workspace: workspace.id.clone(), name: workspace.name.clone() };
    unsent_on(tx, &workspace.id, (FollowEnd::NotMade, news), FilesLetGo::default(), at_ms)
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
        let judged = unsent_on(&tx, workspace, (FollowEnd::PromptNotTaken, news), files, self.clock.now_ms())?;
        tx.commit()?;
        Ok(judged)
    }
}

/// Ends the follow of `workspace`'s start, if it's still open, now that the start will send nothing. `files` are what
/// it kept, let go of whether or not the agent still followed it.
fn unsent_on(
    tx: &Transaction<'_>,
    workspace: &WorkspaceId,
    ended: (FollowEnd, FollowNews),
    files: FilesLetGo,
    at_ms: i64,
) -> Result<Judged, StoreError> {
    let mut judged = match open_start_on(tx, workspace)? {
        Some(open) => end_on(tx, open, ended, at_ms)?,
        None => Judged::default(),
    };
    judged.files.extend(files);
    Ok(judged)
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

fn workspace_of(conn: &Connection, session: &SessionId) -> Result<WorkspaceId, StoreError> {
    let query = "SELECT workspace_id FROM chats WHERE id = ?";
    let workspace = conn.query_row(query, [session.as_str()], OneValue::read::<String>).optional()?;
    workspace.map(WorkspaceId::from).ok_or_else(|| StoreError::NotFound { kind: "session", id: session.to_string() })
}

fn dropped(workspace: WorkspaceId, session: Option<SessionId>, why: PromptDrop) -> (FollowEnd, FollowNews) {
    (FollowEnd::PromptNotTaken, FollowNews::PromptDropped { chat_follow_id: None, workspace, session, why })
}

/// Ends `open` as `how` says, telling its chat `news`.
fn end_on(
    tx: &Transaction<'_>,
    open: (Follow, Told),
    (how, mut news): (FollowEnd, FollowNews),
    at_ms: i64,
) -> Result<Judged, StoreError> {
    if let FollowNews::PromptTaken { chat_follow_id, .. }
    | FollowNews::PromptDropped { chat_follow_id, .. }
    | FollowNews::ChatNotStarted { chat_follow_id, .. }
    | FollowNews::SettingsRefused { chat_follow_id, .. } = &mut news
    {
        chat_follow_id.clone_from(&open.1.chat_follow_id);
    }
    let mut judged = Judged::default();
    judged.end_on(tx, open, FollowEnded { at_ms, how }, Some(news))?;
    Ok(judged)
}
