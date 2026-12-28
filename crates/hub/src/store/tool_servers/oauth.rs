use protocol::client::mcp_oauth::{Registration, Saved};
use protocol::model::{ProjectId, ToolServerId};
use rusqlite::{OptionalExtension as _, Row, Transaction, params};

use super::super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock, rev_of};
use crate::login_files::LoginFile;

pub(crate) struct OAuthClient {
    pub(crate) id: i64,
    pub(crate) saved: Saved,
    pub(crate) file: Option<LoginFile>,
}

pub(crate) enum Binding<'a> {
    Existing(i64),
    New { project: &'a ProjectId, registration: &'a Registration, name: &'a str, file: Option<&'a LoginFile> },
}

impl Binding<'_> {
    /// Called in the transaction writing the first grant. A failed connection never leaves a new client behind.
    pub(super) fn bind(&self, tx: &Transaction<'_>) -> rusqlite::Result<i64> {
        match self {
            Self::Existing(id) => Ok(*id),
            Self::New { project, registration, name, file } => {
                tx.execute(
                    "INSERT INTO oauth_clients(project_id,issuer,client_id,name,secret_file) VALUES (?,?,?,?,?)",
                    params![
                        project.as_str(),
                        registration.issuer,
                        registration.client_id,
                        name,
                        file.map(LoginFile::as_str)
                    ],
                )?;
                Ok(tx.last_insert_rowid())
            }
        }
    }
}

columns! { struct App { id, issuer, client_id, name, secret_file, rev } }

fn client(row: &Row<'_>) -> rusqlite::Result<OAuthClient> {
    let c = App::at(0);
    let secret: Option<String> = row.at(c.secret_file)?;
    let registration = Registration { issuer: row.at(c.issuer)?, client_id: row.at(c.client_id)? };
    let saved = Saved {
        registration,
        name: row.at(c.name)?,
        has_secret: secret.is_some(),
        servers: Vec::new(),
        revision: rev_of(row, c.rev)?,
    };
    Ok(OAuthClient { id: row.at(c.id)?, saved, file: secret.as_deref().and_then(LoginFile::parse) })
}

impl Store {
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn seed_oauth_client(&self, client: &Binding<'_>, servers: &[ToolServerId]) -> Result<(), StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let id = client.bind(&tx)?;
        for server in servers {
            tx.execute("UPDATE tool_servers SET oauth_client = ? WHERE id = ?", params![id, server.as_str()])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn oauth_clients(&self, project: &ProjectId) -> Result<Vec<OAuthClient>, StoreError> {
        let conn = lock(&self.reader);
        let select = format!(
            "SELECT {} FROM oauth_clients WHERE project_id=? ORDER BY issuer,name COLLATE NOCASE,id",
            App::LIST
        );
        let mut statement = conn.prepare_cached(&select)?;
        let clients = statement.query_map([project.as_str()], client)?;
        let mut servers = conn.prepare_cached("SELECT id FROM tool_servers WHERE oauth_client=? ORDER BY id")?;
        let mut result = Vec::new();
        for client in clients {
            let mut client = client?;
            client.saved.servers = servers
                .query_map([client.id], OneValue::read::<String>)?
                .map(|id| id.map(ToolServerId::from))
                .collect::<rusqlite::Result<_>>()?;
            result.push(client);
        }
        Ok(result)
    }

    pub(crate) fn bound_client(&self, server: &ToolServerId) -> Result<Option<OAuthClient>, StoreError> {
        let select = format!(
            "SELECT {} FROM oauth_clients WHERE id=(SELECT oauth_client FROM tool_servers WHERE id=?)",
            App::LIST
        );
        Ok(lock(&self.reader).query_row(&select, [server.as_str()], client).optional()?)
    }

    pub(crate) fn oauth_files(&self) -> Result<Vec<LoginFile>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement =
            conn.prepare_cached("SELECT secret_file FROM oauth_clients WHERE secret_file IS NOT NULL")?;
        let files = statement.query_map([], OneValue::read::<String>)?;
        Ok(files.collect::<rusqlite::Result<Vec<_>>>()?.iter().filter_map(|name| LoginFile::parse(name)).collect())
    }

    pub(crate) fn edit_oauth_client(&self, id: i64, name: &str, file: Option<&LoginFile>) -> Result<(), StoreError> {
        self.transaction(|tx| {
            tx.execute(
                "UPDATE oauth_clients SET name=?2,secret_file=?3 WHERE id=?1 AND (name IS NOT ?2 OR secret_file IS NOT ?3)",
                params![id, name, file.map(LoginFile::as_str)],
            )?;
            Ok(())
        })
    }

    pub(crate) fn remove_oauth_client(&self, id: i64) -> Result<(), StoreError> {
        self.transaction(|tx| {
            tx.execute("DELETE FROM oauth_clients WHERE id=?", [id])?;
            Ok(())
        })
    }
}
