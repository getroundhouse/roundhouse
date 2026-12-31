use protocol::model::{ChatId, Title, TitleSource, Workspace, WorkspaceId};
use rusqlite::{OptionalExtension, Row, Transaction, params};

use super::super::workspaces::workspace_from_row;
use super::super::{Fact, MadeByRequest, Saved, Store, StoreError, WorkspaceFact, lock, text_of};
use crate::store::Chat;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retitle<'a> {
    /// Only where there's no title yet.
    FirstLine,
    /// Only over a first line, or where there's no title yet, so a title typed meanwhile stays.
    Generated,
    /// Over the title there when they asked, however it was `set`, and only that one, so a title set meanwhile stays.
    /// That includes the same words typed by hand, which is someone keeping a generated title.
    Regenerated { over: Option<&'a Title>, set: TitleSource },
    /// Over any title.
    ByHand,
}

pub struct Retitled<T> {
    pub record: T,
    pub changed: bool,
}

impl Store {
    pub fn retitle_workspace(
        &self,
        id: &WorkspaceId,
        title: &Title,
        how: Retitle<'_>,
    ) -> Result<Retitled<Workspace>, StoreError> {
        self.retitle(TitleTarget::Workspace(id.clone()), title, how, workspace_from_row)
    }

    pub(crate) fn retitle_chat(
        &self,
        id: &ChatId,
        title: &Title,
        how: Retitle<'_>,
    ) -> Result<Retitled<Chat>, StoreError> {
        self.retitle(TitleTarget::Chat(id.clone()), title, how, Chat::from_row)
    }

    fn retitle<T>(
        &self,
        target: TitleTarget,
        title: &Title,
        how: Retitle<'_>,
        from_row: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Retitled<T>, StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        let result = target.write(&tx, title, how, from_row)?;
        let workspace = match &target {
            TitleTarget::Chat(id) if result.changed => Some(super::super::chats::workspace_of(&tx, id)?),
            TitleTarget::Workspace(_) | TitleTarget::Chat(_) => None,
        };
        self.commit_rpc(tx, || match &target {
            TitleTarget::Workspace(id) => Saved::Workspace(id.clone()),
            TitleTarget::Chat(id) => Saved::Chat(id.clone()),
        })?;
        if result.changed {
            match target {
                TitleTarget::Workspace(id) => self.workspace_changed(&id, &[WorkspaceFact::Label]),
                TitleTarget::Chat(id) => {
                    if let Some(workspace) = workspace {
                        self.chat_changed(&id, &workspace, &[Fact::Title]);
                    }
                }
            }
        }
        Ok(result)
    }
}

pub(crate) enum Renamed {
    Workspace(Box<Workspace>),
    Chat(Chat),
}

pub(crate) enum TitleTarget {
    Workspace(WorkspaceId),
    Chat(ChatId),
}

struct Table<'a> {
    id: &'a str,
    name: &'static str,
    kind: &'static str,
    select: fn(&str) -> String,
}

impl TitleTarget {
    fn table(&self) -> Table<'_> {
        match self {
            Self::Chat(id) => Table { id: id.as_str(), name: "chats", kind: "chat", select: Chat::select },
            Self::Workspace(id) => {
                Table { id: id.as_str(), name: "workspaces", kind: "workspace", select: Workspace::select }
            }
        }
    }

    pub(super) fn by_hand(&self, tx: &Transaction<'_>, title: &Title) -> Result<Retitled<Renamed>, StoreError> {
        self.write(tx, title, Retitle::ByHand, |row| match self {
            Self::Workspace(_) => workspace_from_row(row).map(Box::new).map(Renamed::Workspace),
            Self::Chat(_) => Chat::from_row(row).map(Renamed::Chat),
        })
    }

    /// Reads the record back on the writer, so what comes back is what the update left.
    pub(in crate::store) fn write<T>(
        &self,
        conn: &Transaction<'_>,
        title: &Title,
        how: Retitle<'_>,
        from_row: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Retitled<T>, StoreError> {
        let Table { id, name, kind, select } = self.table();
        let sql = |condition: &str| {
            format!("UPDATE {name} SET title = ?1, title_source = ?2 WHERE id = ?3 AND ({condition})")
        };
        let write = |source, condition| conn.execute(&sql(condition), params![title.as_str(), text_of(&source), id]);
        let changed = match how {
            Retitle::FirstLine => write(TitleSource::FirstLine, "title IS NULL"),
            Retitle::Generated => write(TitleSource::Generated, "title IS NULL OR title_source = 'first_line'"),
            Retitle::ByHand => write(TitleSource::ByHand, "title IS NOT ?1 OR title_source IS NOT ?2"),
            Retitle::Regenerated { over, set } => conn.execute(
                &sql("title IS ?4 AND title_source = ?5"),
                params![title.as_str(), text_of(&TitleSource::Generated), id, over.map(Title::as_str), text_of(&set)],
            ),
        }? > 0;
        let record = conn
            .query_row(&select("WHERE id = ?"), [id], from_row)
            .optional()?
            .ok_or_else(|| StoreError::NotFound { kind, id: id.to_string() })?;
        Ok(Retitled { record, changed })
    }
}
