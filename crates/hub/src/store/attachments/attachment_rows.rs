use protocol::attachment::{Attachment, MAX_PER_PROMPT};
use protocol::model::{AttachmentId, SessionId, WorkspaceId};
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::super::new_workspace_draft::read_draft_file;
use super::super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock, text_at, text_of};
use crate::attachment_files::FileFor;

/// Only a client's can be in a draft, so only those can a client have the hub let go of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddedBy {
    /// A person's file, or one an agent's start carried, which is let go of as a person's is.
    Client,
    /// An image a tool sent, or one the agent's text points to.
    Agent,
}

impl Store {
    /// Adds the attachment to the session, unless it has one with its ID already. Returns the one recorded, so adding
    /// the same ID again returns the first.
    pub fn add_attachment(
        &self,
        session_id: &SessionId,
        attachment: &Attachment,
        by: AddedBy,
    ) -> Result<Attachment, StoreError> {
        let conn = lock(&self.writer);
        // Under the writer's lock, so a session deleted meanwhile is found missing rather than failing the insert.
        let session: Option<i64> =
            conn.query_row("SELECT 1 FROM chats WHERE id = ?", [session_id.as_str()], OneValue::read).optional()?;
        if session.is_none() {
            return Err(StoreError::NotFound { kind: "session", id: session_id.to_string() });
        }
        add_on(&conn, session_id, attachment, by, self.clock.now_ms())?;
        read_attachment(&conn, session_id, &attachment.id)?.ok_or_else(|| not_found(&attachment.id))
    }

    pub fn attachment(&self, session_id: &SessionId, id: &AttachmentId) -> Result<Option<Attachment>, StoreError> {
        read_attachment(&lock(&self.reader), session_id, id)
    }

    /// Where the worker put `id` in the worktree, if a prompt has carried it there.
    pub fn attachment_placed_at(
        &self,
        session_id: &SessionId,
        id: &AttachmentId,
    ) -> Result<Option<String>, StoreError> {
        let placed: Option<Option<String>> = lock(&self.reader)
            .query_row(
                "SELECT placed_at FROM attachments WHERE session_id = ? AND id = ?",
                params![session_id.as_str(), id.as_str()],
                OneValue::read,
            )
            .optional()?;
        placed.ok_or_else(|| not_found(id))
    }

    pub fn set_attachment_placed_at(
        &self,
        session_id: &SessionId,
        id: &AttachmentId,
        path: &str,
    ) -> Result<(), StoreError> {
        let changed = lock(&self.writer).execute(
            "UPDATE attachments SET placed_at = ? WHERE session_id = ? AND id = ?",
            params![path, session_id.as_str(), id.as_str()],
        )?;
        if changed == 0 { Err(not_found(id)) } else { Ok(()) }
    }

    /// Oldest first across the workspace's chats, as [`Store::workspace_prompt_lines`] lists the prompts, then in the
    /// order each prompt carried them.
    pub fn workspace_prompt_images(
        &self,
        workspace_id: &WorkspaceId,
    ) -> Result<Vec<(SessionId, Attachment)>, StoreError> {
        let conn = lock(&self.reader);
        columns! {
            struct ImageColumns { session_id = "e.session_id", attachment = "a.value" }
        }
        let c = ImageColumns::at(0);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM chats s \
             JOIN events e ON e.session_id = s.id AND e.kind = 'user_prompt' \
             JOIN json_each(e.body, '$.attachments') a \
             WHERE s.workspace_id = ? ORDER BY e.ts_ms, s.created_at_ms, e.seq, a.key",
            ImageColumns::LIST
        ))?;
        let mut rows = statement.query([workspace_id.as_str()])?;
        let mut images = Vec::new();
        while let Some(row) = rows.next()? {
            let attachment: Attachment = serde_json::from_str(&row.at::<String>(c.attachment)?)?;
            if attachment.media_type.is_bitmap() {
                images.push((SessionId::from(row.at::<String>(c.session_id)?), attachment));
            }
        }
        Ok(images)
    }

    /// The attachments `ids` names, in the same order. Fails on the first the session doesn't have.
    pub fn attachments(&self, session_id: &SessionId, ids: &[AttachmentId]) -> Result<Vec<Attachment>, StoreError> {
        let conn = lock(&self.reader);
        ids.iter().map(|id| required_attachment(&conn, session_id, id)).collect()
    }

    pub(crate) fn file(&self, kept_for: &FileFor, id: &AttachmentId) -> Result<Option<Attachment>, StoreError> {
        file_on(&lock(&self.reader), kept_for, id)
    }

    /// Whether the agent added `id` to what it's kept for, as an image or a video its text points to, rather than a
    /// client. Only a session's file can be one the agent added.
    pub(crate) fn added_by_agent(&self, kept_for: &FileFor, id: &AttachmentId) -> Result<bool, StoreError> {
        let FileFor::Session(session_id) = kept_for else { return Ok(false) };
        let by_client: Option<bool> = lock(&self.reader)
            .query_row(
                "SELECT by_client FROM attachments WHERE session_id = ? AND id = ?",
                params![session_id.as_str(), id.as_str()],
                OneValue::read,
            )
            .optional()?;
        Ok(by_client == Some(false))
    }

    /// Returns the one recorded, so adding the same ID again returns the first.
    pub(crate) fn add_file(
        &self,
        kept_for: &FileFor,
        file: &Attachment,
        by: AddedBy,
    ) -> Result<Attachment, StoreError> {
        match kept_for {
            FileFor::Session(session_id) => self.add_attachment(session_id, file, by),
            FileFor::NewWorkspace => self.add_new_workspace_draft_file(file),
            // Recorded in the start, with the rest of what it was asked for, and never one at a time.
            FileFor::Start(_) => Err(not_found(&file.id)),
        }
    }

    /// Lets go of the file `id` if a client added it. Says whether it did, so the caller lets go of its bytes too.
    pub(crate) fn let_go_of_file(&self, kept_for: &FileFor, id: &AttachmentId) -> Result<bool, StoreError> {
        match kept_for {
            FileFor::Session(session_id) => self.let_go_of_attachment(session_id, id),
            FileFor::NewWorkspace => self.let_go_of_new_workspace_draft_file(id),
            // Let go of with the start, as `crate::store::FilesLetGo` says.
            FileFor::Start(_) => Ok(false),
        }
    }
}

/// Adds the attachment to the session on `conn`, unless it has one with its ID already.
pub(in super::super) fn add_on(
    conn: &Connection,
    session_id: &SessionId,
    attachment: &Attachment,
    by: AddedBy,
    at_ms: i64,
) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO attachments (session_id, id, name, media_type, size_bytes, created_at_ms, by_client)
         VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT (session_id, id) DO NOTHING",
        params![
            session_id.as_str(),
            attachment.id.as_str(),
            attachment.name,
            text_of(&attachment.media_type),
            attachment.size_bytes.cast_signed(),
            at_ms,
            by == AddedBy::Client,
        ],
    )?;
    Ok(())
}

fn file_on(conn: &Connection, kept_for: &FileFor, id: &AttachmentId) -> Result<Option<Attachment>, StoreError> {
    match kept_for {
        FileFor::Session(session_id) => read_attachment(conn, session_id, id),
        FileFor::NewWorkspace => read_draft_file(conn, id),
        // No client reads a start's files.
        FileFor::Start(_) => Ok(None),
    }
}

/// The files a draft names, as the hub has them for what they're kept for. One it hasn't been given is left out, as
/// are any past what a prompt can carry.
pub(in super::super) fn named_on(
    conn: &Connection,
    kept_for: &FileFor,
    ids: &[AttachmentId],
) -> Result<Vec<Attachment>, StoreError> {
    let mut files = Vec::new();
    for id in ids.iter().take(MAX_PER_PROMPT) {
        files.extend(file_on(conn, kept_for, id)?);
    }
    Ok(files)
}

columns! {
    pub(in super::super) struct FileColumns { name, media_type, size_bytes }
}

pub(in super::super) fn file_from_row(row: &Row<'_>, id: &AttachmentId) -> rusqlite::Result<Attachment> {
    let c = FileColumns::at(0);
    Ok(Attachment {
        id: id.clone(),
        name: row.at(c.name)?,
        media_type: text_at(row, c.media_type)?,
        size_bytes: row.at::<i64>(c.size_bytes)?.cast_unsigned(),
    })
}

pub(in super::super) fn read_attachment(
    conn: &Connection,
    session_id: &SessionId,
    id: &AttachmentId,
) -> Result<Option<Attachment>, StoreError> {
    let attachment = conn
        .query_row(
            &format!("SELECT {} FROM attachments WHERE session_id = ? AND id = ?", FileColumns::LIST),
            params![session_id.as_str(), id.as_str()],
            |row| file_from_row(row, id),
        )
        .optional()?;
    Ok(attachment)
}

pub(in super::super) fn required_attachment(
    conn: &Connection,
    session: &SessionId,
    id: &AttachmentId,
) -> Result<Attachment, StoreError> {
    read_attachment(conn, session, id)?.ok_or_else(|| not_found(id))
}

fn not_found(id: &AttachmentId) -> StoreError {
    StoreError::NotFound { kind: "attachment", id: id.to_string() }
}
