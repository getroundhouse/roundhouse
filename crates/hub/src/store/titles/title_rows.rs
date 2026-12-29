use protocol::model::{Record, Session, SessionId, Title, TitleSource, Workspace, WorkspaceId};
use rusqlite::{OptionalExtension, Row, Transaction, params};

use super::super::sessions::session_from_row;
use super::super::workspaces::workspace_from_row;
use super::super::{MadeByRequest, Saved, Store, StoreError, StoredSession, lock, text_of};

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

    pub fn retitle_session(
        &self,
        id: &SessionId,
        title: &Title,
        how: Retitle<'_>,
    ) -> Result<Retitled<Session>, StoreError> {
        self.retitle(TitleTarget::Chat(id.clone()), title, how, session)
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
        self.commit_rpc(tx, || match target {
            TitleTarget::Workspace(id) => Saved::Workspace(id),
            TitleTarget::Chat(id) => Saved::Session(id),
        })?;
        Ok(result)
    }
}

pub(super) fn session(row: &Row<'_>) -> rusqlite::Result<Session> {
    session_from_row(row).map(|stored| stored.session)
}

pub(crate) enum TitleTarget {
    Workspace(WorkspaceId),
    Chat(SessionId),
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
            Self::Workspace(id) => {
                Table { id: id.as_str(), name: "workspaces", kind: "workspace", select: Workspace::select }
            }
            Self::Chat(id) => Table { id: id.as_str(), name: "chats", kind: "session", select: StoredSession::select },
        }
    }

    pub(super) fn by_hand(&self, tx: &Transaction<'_>, title: &Title) -> Result<Retitled<Record>, StoreError> {
        self.write(tx, title, Retitle::ByHand, |row| match self {
            Self::Workspace(_) => workspace_from_row(row).map(Record::Workspace),
            Self::Chat(_) => session(row).map(Record::Session),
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
