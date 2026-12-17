use protocol::client::ApiError;
use protocol::model::{Record, Session, SessionId, Title, TitleSource, Workspace, WorkspaceId};
use rusqlite::{OptionalExtension, Row, Transaction, params};

use super::super::sessions::{SessionColumns, session_from_row};
use super::super::workspaces::{WorkspaceColumns, workspace_from_row};
use super::super::{ByColumn, Columns, Saved, Store, StoreError, columns, lock, text_at, text_of};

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

impl Retitle<'_> {
    pub(super) fn source(self) -> TitleSource {
        match self {
            Retitle::FirstLine => TitleSource::FirstLine,
            Retitle::Generated | Retitle::Regenerated { .. } => TitleSource::Generated,
            Retitle::ByHand => TitleSource::ByHand,
        }
    }

    /// The titles this replaces, as an SQL condition. [`Retitle::Regenerated`] also needs the title to be the one it
    /// names, which [`TitleTarget::write`] checks.
    pub(super) fn replaces(self) -> &'static str {
        match self {
            Retitle::FirstLine => "title IS NULL",
            Retitle::Generated => "title IS NULL OR title_source = 'first_line'",
            Retitle::Regenerated { .. } => "TRUE",
            Retitle::ByHand => "title IS NOT ?1 OR title_source IS NOT ?2",
        }
    }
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
        self.retitle(TitleTarget::Workspace(id.clone()), title, how, || Ok(()), workspace_from_row)
    }

    pub fn retitle_session(
        &self,
        id: &SessionId,
        title: &Title,
        how: Retitle<'_>,
    ) -> Result<Retitled<Session>, StoreError> {
        self.retitle(TitleTarget::Chat(id.clone()), title, how, || Ok(()), session)
    }

    /// Goes at client protocol 8. A fresh JSON edit still commits its ID-only receipt.
    pub(crate) fn rename_workspace(
        &self,
        id: WorkspaceId,
        title: &Title,
        authorize: impl FnOnce() -> Result<(), ApiError>,
    ) -> Result<Retitled<Workspace>, ApiError> {
        self.retitle(TitleTarget::Workspace(id), title, Retitle::ByHand, authorize, workspace_from_row)
    }

    /// Goes at client protocol 8 with the JSON chat rename.
    pub(crate) fn rename_chat(
        &self,
        id: SessionId,
        title: &Title,
        authorize: impl FnOnce() -> Result<(), ApiError>,
    ) -> Result<Retitled<Session>, ApiError> {
        self.retitle(TitleTarget::Chat(id), title, Retitle::ByHand, authorize, session)
    }

    // Goes at client protocol 8. Drop the authorization argument and use StoreError for generation and MCP.
    fn retitle<T, E: From<StoreError>>(
        &self,
        target: TitleTarget,
        title: &Title,
        how: Retitle<'_>,
        authorize: impl FnOnce() -> Result<(), E>,
        from_row: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Retitled<T>, E> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction().map_err(StoreError::from)?;
        authorize()?;
        let result = target.write(&tx, title, how, from_row)?;
        self.commit_rpc(tx, || match target {
            TitleTarget::Workspace(id) => Saved::Workspace(id),
            TitleTarget::Chat(id) => Saved::Session(id),
        })?;
        Ok(result)
    }
}

fn session(row: &Row<'_>) -> rusqlite::Result<Session> {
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
    columns: &'static str,
}

impl TitleTarget {
    fn table(&self) -> Table<'_> {
        match self {
            Self::Workspace(id) => {
                Table { id: id.as_str(), name: "workspaces", kind: "workspace", columns: WorkspaceColumns::LIST }
            }
            Self::Chat(id) => {
                Table { id: id.as_str(), name: "sessions", kind: "session", columns: SessionColumns::LIST }
            }
        }
    }

    pub(super) fn exists(&self, tx: &Transaction<'_>) -> Result<bool, StoreError> {
        let Table { id, name, .. } = self.table();
        Ok(tx.prepare_cached(&format!("SELECT 1 FROM {name} WHERE id = ?"))?.exists([id])?)
    }

    pub(super) fn by_hand(&self, tx: &Transaction<'_>, title: &Title) -> Result<Retitled<Record>, StoreError> {
        self.write(tx, title, Retitle::ByHand, |row| match self {
            Self::Workspace(_) => workspace_from_row(row).map(Record::Workspace),
            Self::Chat(_) => session(row).map(Record::Session),
        })
    }

    /// Reads the record back on the writer, so what comes back is what the update left.
    fn write<T>(
        &self,
        conn: &Transaction<'_>,
        title: &Title,
        how: Retitle<'_>,
        from_row: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Retitled<T>, StoreError> {
        let Table { id, name, kind, columns } = self.table();
        // Read on the writer, which stays locked until the update is done, so no title is set in between.
        let still_there = match how {
            Retitle::Regenerated { over, set } => {
                columns! {
                    struct Titled { title, title_source }
                }
                let c = Titled::at(0);
                let read = format!("SELECT {} FROM {name} WHERE id = ?", Titled::LIST);
                let now = conn.query_row(&read, [id], |row| {
                    Ok((row.at::<Option<String>>(c.title)?, text_at::<TitleSource>(row, c.title_source)?))
                });
                // One that's missing is found missing below.
                now.optional()?
                    .is_none_or(|(title, source)| title.as_deref() == over.map(Title::as_str) && source == set)
            }
            Retitle::FirstLine | Retitle::Generated | Retitle::ByHand => true,
        };
        // In brackets, so a rule with an OR in it can't reach past this record.
        let update = format!("UPDATE {name} SET title = ?1, title_source = ?2 WHERE id = ?3 AND ({})", how.replaces());
        let changed = still_there && conn.execute(&update, params![title.as_str(), text_of(&how.source()), id])? > 0;
        let record = conn
            .query_row(&format!("SELECT {columns} FROM {name} WHERE id = ?"), [id], from_row)
            .optional()?
            .ok_or_else(|| StoreError::NotFound { kind, id: id.to_string() })?;
        Ok(Retitled { record, changed })
    }
}
