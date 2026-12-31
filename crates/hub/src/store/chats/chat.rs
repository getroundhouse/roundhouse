//! The durable chat exists before a scheduler, a conversation or a worker has anything to do.
use protocol::capability::approvals::ApprovalMode;
use protocol::model::{ChatId, ClientRequestId, Rev, StartedBy, Title, TitleSource, WorkspaceId, WorkspaceStatus};
use protocol::prompt::ComposerSelection;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::super::made::{Made, MadeByRequest, made_by};
use super::super::operations::{Operation, Previous};
use super::super::started_by::{started_by_at, started_by_column};
use super::super::workspaces::workspace_on;
use super::super::{ByColumn, Columns, Fact, Saved, Store, StoreError, columns, lock, rev_of, text_at, text_of};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Chat {
    pub id: ChatId,
    pub workspace_id: WorkspaceId,
    pub created_at_ms: i64,
    pub started_by: StartedBy,
    pub title: Option<Title>,
    pub title_source: TitleSource,
    pub closed_at_ms: Option<i64>,
    pub rev: Rev,
}

impl Chat {
    pub(crate) fn is_open(&self) -> bool {
        self.closed_at_ms.is_none()
    }
}

columns! {
    pub(in crate::store) struct ChatColumns { id, workspace_id, created_at_ms, started_by, title, title_source, closed_at_ms, rev }
}

impl MadeByRequest for Chat {
    fn select(suffix: &str) -> String {
        format!("SELECT {} FROM chats {suffix}", ChatColumns::LIST)
    }

    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        let c = ChatColumns::at(0);
        Ok(Self {
            id: row.at::<String>(c.id)?.into(),
            workspace_id: row.at::<String>(c.workspace_id)?.into(),
            created_at_ms: row.at(c.created_at_ms)?,
            started_by: started_by_at(row, c.started_by)?,
            title: row.at::<Option<String>>(c.title)?.map(Title::stored),
            title_source: text_at(row, c.title_source)?,
            closed_at_ms: row.at(c.closed_at_ms)?,
            rev: rev_of(row, c.rev)?,
        })
    }
}

pub(in crate::store) fn chat_on(conn: &Connection, id: &ChatId) -> Result<Chat, StoreError> {
    let query = Chat::select("WHERE id = ?");
    conn.prepare_cached(&query)?
        .query_row([id.as_str()], Chat::from_row)
        .optional()?
        .ok_or_else(|| StoreError::NotFound { kind: "chat", id: id.to_string() })
}

/// An initial choice for the composer and for a first launch. Later edits have separate owners.
pub(crate) struct NewChat {
    pub id: ChatId,
    pub workspace: WorkspaceId,
    pub by: StartedBy,
    pub initial_title: Option<Title>,
    pub composer: ComposerSelection,
    pub mode: ApprovalMode,
    pub conversation: Option<protocol::model::AgentConversationId>,
}

impl NewChat {
    pub(in crate::store) fn insert(
        &self,
        tx: &Transaction<'_>,
        now: i64,
        request: Option<&ClientRequestId>,
    ) -> Result<(), StoreError> {
        tx.prepare_cached(
            "INSERT INTO chats
            (id,workspace_id,created_at_ms,started_by,composer,client_request_id,title,title_source)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        )?
        .execute(params![
            self.id.as_str(),
            self.workspace.as_str(),
            now,
            started_by_column(&self.by)?,
            serde_json::to_string(&self.composer)?,
            request.map(ClientRequestId::as_str),
            self.initial_title.as_ref().map(Title::as_str),
            text_of(&if self.initial_title.is_some() { TitleSource::Generated } else { TitleSource::FirstLine }),
        ])?;
        let choice = &self.composer.selection;
        tx.prepare_cached("INSERT INTO chat_execution (chat_id,agent,model,mode,effort,speed,agent_session_id) VALUES (?,?,?,?,?,?,?)")?
            .execute(params![
            self.id.as_str(),
            text_of(&choice.agent),
            choice.model.as_str(),
            serde_json::to_string(&self.mode)?,
            text_of(&choice.effort),
            text_of(&choice.speed),self.conversation.as_ref().map(protocol::model::AgentConversationId::as_str)
        ])?;
        Ok(())
    }
}

/// Recheck on the writer because another client may have opened a suitable chat during preparation.
fn open_on(conn: &Connection, workspace: &WorkspaceId, accepts: fn(&Chat) -> bool) -> Result<Option<Chat>, StoreError> {
    let query = Chat::select("WHERE workspace_id = ? AND closed_at_ms IS NULL ORDER BY created_at_ms DESC, id DESC");
    let mut statement = conn.prepare_cached(&query)?;
    let mut rows = statement.query([workspace.as_str()])?;
    while let Some(row) = rows.next()? {
        let chat = Chat::from_row(row)?;
        if accepts(&chat) {
            return Ok(Some(chat));
        }
    }
    Ok(None)
}

impl Store {
    pub(crate) fn insert_agent_chat(
        &self,
        chat: &NewChat,
        prompt: &crate::scheduling::Submission,
        files: &[protocol::attachment::Attachment],
        follower: Option<&ChatId>,
    ) -> Result<Option<Saved>, StoreError> {
        use super::super::attachments::{AddedBy, add_on};
        use super::super::scheduling::submit_on;
        use super::super::titles::decisions::supplied;

        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let now = self.clock.now_ms();
        if workspace_on(&tx, &chat.workspace)?.status != protocol::model::WorkspaceStatus::Ready {
            return Ok(None);
        }
        chat.insert(&tx, now, None)?;
        for file in files {
            add_on(&tx, &chat.id, file, AddedBy::Client, now)?;
        }
        let title = chat.initial_title.clone().map(|title| supplied(chat.composer.selection.agent, title, false));
        submit_on(&tx, &chat.id, now, prompt, title)?;
        let saved = match follower {
            Some(caller) => {
                Saved::FollowedChat(chat.id.clone(), super::super::follows::ensure_on(&tx, caller, &chat.id, now)?)
            }
            None => Saved::Chat(chat.id.clone()),
        };
        let following = follower.map(|caller| super::workspace_of(&tx, caller)).transpose()?;
        self.commit_rpc(tx, || saved.clone())?;
        self.starts_changed(&chat.by);
        self.chat_changed(&chat.id, &chat.workspace, &[Fact::Record, Fact::Workspace]);
        if let (Some(caller), Some(workspace)) = (follower, following) {
            self.chat_changed(caller, &workspace, &[Fact::Follows]);
        }
        Ok(Some(saved))
    }

    pub(crate) fn open_chat(
        &self,
        workspace: &WorkspaceId,
        accepts: fn(&Chat) -> bool,
    ) -> Result<Option<Chat>, StoreError> {
        open_on(&lock(&self.reader), workspace, accepts)
    }

    pub(crate) fn chat(&self, id: &ChatId) -> Result<Chat, StoreError> {
        chat_on(&lock(&self.reader), id)
    }

    pub(crate) fn chats(&self, workspace: &WorkspaceId) -> Result<Vec<Chat>, StoreError> {
        let query = Chat::select("WHERE workspace_id = ? ORDER BY created_at_ms, id");
        let reader = lock(&self.reader);
        let mut statement = reader.prepare_cached(&query)?;
        let rows = statement.query_map([workspace.as_str()], Chat::from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Check retries and first-chat races on the writer. Creating a chat never starts its agent.
    pub(crate) fn create_chat(
        &self,
        chat: &NewChat,
        creation: Creation<'_>,
    ) -> Result<Option<Made<ChatId>>, StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        let request = match creation {
            Creation::Requested(request) => {
                if let Some(operation) = Operation::current() {
                    match self.previous_on(&tx, operation)? {
                        Previous::Same(_) => return Ok(Some(Made::Earlier(chat.id.clone()))),
                        Previous::Conflict => return Err(StoreError::RequestConflict),
                        Previous::New => {}
                    }
                }
                if let Some(earlier) = made_by::<Chat>(&tx, Some(request))? {
                    if earlier.id != chat.id || earlier.workspace_id != chat.workspace {
                        return Err(StoreError::RequestConflict);
                    }
                    return Ok(Some(Made::Earlier(earlier.id)));
                }
                if self.chat_was_deleted(&chat.id)
                    || tx.prepare_cached("SELECT 1 FROM chats WHERE id = ?")?.exists([chat.id.as_str()])?
                {
                    return Err(StoreError::ChatIdTaken);
                }
                Some(request)
            }
            Creation::FirstOpen(accepts) => {
                if let Some(open) = open_on(&tx, &chat.workspace, accepts)? {
                    return Ok(Some(Made::Earlier(open.id)));
                }
                None
            }
            #[cfg(test)]
            Creation::Seed => return self.insert_chat(tx, chat, None, true).map(Some),
        };
        if workspace_on(&tx, &chat.workspace)?.status != WorkspaceStatus::Ready {
            return Ok(None);
        }
        self.insert_chat(tx, chat, request, request.is_some()).map(Some)
    }

    fn insert_chat(
        &self,
        tx: Transaction<'_>,
        chat: &NewChat,
        request: Option<&ClientRequestId>,
        explicit: bool,
    ) -> Result<Made<ChatId>, StoreError> {
        let now = self.clock.now_ms();
        chat.insert(&tx, now, request)?;
        tx.execute(
            "UPDATE workspaces SET user_active_at_ms = ?1 WHERE id = ?2 AND (start IS NULL OR ?3)",
            params![now, chat.workspace.as_str(), explicit],
        )?;
        self.commit_rpc(tx, || Saved::Chat(chat.id.clone()))?;
        self.starts_changed(&chat.by);
        self.chat_changed(&chat.id, &chat.workspace, &[Fact::Record, Fact::Workspace]);
        Ok(Made::New(chat.id.clone()))
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Creation<'a> {
    /// Search fixtures also populate archived workspaces.
    #[cfg(test)]
    Seed,
    Requested(&'a ClientRequestId),
    FirstOpen(fn(&Chat) -> bool),
}
