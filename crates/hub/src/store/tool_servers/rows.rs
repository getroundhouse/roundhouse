use std::collections::BTreeSet;

use protocol::model::{ProjectId, Rev, ToolServer, ToolServerAuth, ToolServerId, ToolServerName, ToolServerUrl};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::super::{ByColumn, Columns, Store, StoreError, columns, json_at, lock, rev_of};
use super::InProjects;
use crate::login_files::LoginFile;

columns! {
    struct ServerColumns {
        id,
        name,
        url,
        auth,
        secret_file,
        projects,
        only_in = "(SELECT json_group_array(project_id) FROM project_tool_servers WHERE server_id = tool_servers.id)",
        rev,
    }
}

/// What a server's row says of its projects: every one, or only those `project_tool_servers` has a row of it for.
const EVERY: &str = "every";

const ONLY: &str = "only";

/// A choice this build can't read, which only a newer build's row could hold, is `Unknown`.
fn in_projects_at(row: &Row<'_>) -> rusqlite::Result<InProjects> {
    let c = ServerColumns::at(0);
    Ok(match row.at::<String>(c.projects)?.as_str() {
        EVERY => InProjects::Every,
        ONLY => {
            let projects: Option<BTreeSet<ProjectId>> = json_at(row, c.only_in)?;
            InProjects::Only { projects: projects.unwrap_or_default() }
        }
        _ => InProjects::Unknown,
    })
}

#[derive(Clone, Copy)]
pub(crate) struct AddingToolServer<'a> {
    pub(crate) id: &'a ToolServerId,
    pub(crate) name: &'a ToolServerName,
    pub(crate) url: &'a ToolServerUrl,
    pub(crate) auth: &'a ToolServerAuth,
    /// `None` for one that doesn't know them.
    pub(crate) secret: Option<&'a LoginFile>,
    /// `None` for one every project has.
    pub(crate) project: Option<&'a ProjectId>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct EditingToolServer<'a> {
    pub(crate) name: Option<&'a ToolServerName>,
    pub(crate) url: Option<&'a ToolServerUrl>,
    pub(crate) known_by: Option<KnownBy<'a>>,
}

#[derive(Clone, Copy)]
pub(crate) struct KnownBy<'a> {
    pub(crate) auth: &'a ToolServerAuth,
    pub(crate) secret: Option<&'a LoginFile>,
}

/// A way of knowing the person this build can't read, which only a newer build's row could hold, is `Unknown`.
fn server_at(row: &Row<'_>) -> rusqlite::Result<ToolServer> {
    let c = ServerColumns::at(0);
    Ok(ToolServer {
        id: row.at::<String>(c.id)?.into(),
        name: ToolServerName::stored(row.at(c.name)?),
        url: ToolServerUrl::stored(row.at(c.url)?),
        auth: json_at(row, c.auth)?.unwrap_or(ToolServerAuth::Unknown),
        rev: rev_of(row, c.rev)?,
    })
}

/// `None` for one the hub doesn't make, and for a row that says none.
fn secret_at(row: &Row<'_>) -> rusqlite::Result<Option<LoginFile>> {
    let c = ServerColumns::at(0);
    Ok(row.at::<Option<String>>(c.secret_file)?.as_deref().and_then(LoginFile::parse))
}

/// Every tool server, in the order `protocol` lists them in.
pub(in super::super) fn tool_servers(conn: &Connection) -> rusqlite::Result<Vec<ToolServer>> {
    let mut statement = conn.prepare_cached(&format!("SELECT {} FROM tool_servers", ServerColumns::LIST))?;
    let mut servers = statement.query_map([], server_at)?.collect::<rusqlite::Result<Vec<_>>>()?;
    servers.sort_by(ToolServer::by_name);
    Ok(servers)
}

fn row_of(conn: &Connection, id: &ToolServerId) -> rusqlite::Result<Option<(ToolServer, Option<LoginFile>)>> {
    let select = format!("SELECT {} FROM tool_servers WHERE id = ?", ServerColumns::LIST);
    conn.query_row(&select, [id.as_str()], |row| Ok((server_at(row)?, secret_at(row)?))).optional()
}

/// Only the last project using a connection takes it with it. Check before the project deletion
/// cascades to the assignments that distinguish its servers from other projects' servers.
pub(in super::super) fn remove_private_servers(
    conn: &Connection,
    project: &ProjectId,
) -> rusqlite::Result<Vec<(ToolServerId, Option<LoginFile>)>> {
    columns! { struct Removed { id, secret_file } }
    let c = Removed::at(0);
    let mut remove = conn.prepare_cached(&format!(
        "DELETE FROM tool_servers WHERE projects = ?2 AND id IN (
            SELECT server_id FROM project_tool_servers WHERE project_id = ?1
        ) AND NOT EXISTS (
            SELECT 1 FROM project_tool_servers WHERE server_id = tool_servers.id AND project_id != ?1
        ) RETURNING {}",
        Removed::LIST,
    ))?;
    remove
        .query_map([project.as_str(), ONLY], |row| {
            let file: Option<String> = row.at(c.secret_file)?;
            Ok((row.at::<String>(c.id)?.into(), file.as_deref().and_then(LoginFile::parse)))
        })?
        .collect()
}

impl Store {
    /// The file is `None` for one that doesn't know them, and for a file the hub doesn't make.
    pub(crate) fn tool_server(&self, id: &ToolServerId) -> Result<Option<(ToolServer, Option<LoginFile>)>, StoreError> {
        Ok(row_of(&lock(&self.reader), id)?)
    }

    /// Each server with the projects that have it, in the order `protocol` lists the servers in.
    pub(crate) fn tool_servers_in_projects(&self) -> Result<Vec<(ToolServer, InProjects)>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!("SELECT {} FROM tool_servers", ServerColumns::LIST))?;
        let rows = statement.query_map([], |row| Ok((server_at(row)?, in_projects_at(row)?)))?;
        let mut servers = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        servers.sort_by(|(one, _), (other, _)| one.by_name(other));
        Ok(servers)
    }

    /// One server with the projects that have it. `None` when there's no such server.
    pub(crate) fn tool_server_in_projects(
        &self,
        id: &ToolServerId,
    ) -> Result<Option<(ToolServer, InProjects)>, StoreError> {
        let select = format!("SELECT {} FROM tool_servers WHERE id = ?", ServerColumns::LIST);
        let read = |row: &Row| Ok((server_at(row)?, in_projects_at(row)?));
        Ok(lock(&self.reader).query_row(&select, [id.as_str()], read).optional()?)
    }

    /// The file is `None` for one the hub doesn't make. A server that doesn't know the person names none, so it isn't
    /// here, and tidying leaves it.
    pub(crate) fn tool_servers_with_secrets(&self) -> Result<Vec<(ToolServer, Option<LoginFile>)>, StoreError> {
        let conn = lock(&self.reader);
        let select = format!("SELECT {} FROM tool_servers WHERE secret_file IS NOT NULL", ServerColumns::LIST);
        let mut statement = conn.prepare_cached(&select)?;
        let rows = statement.query_map([], |row| Ok((server_at(row)?, secret_at(row)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Its secret is in its file already. On disk before this returns, so a secret the hub has said it holds isn't lost
    /// to a power cut.
    pub(crate) fn add_tool_server(&self, adding: &AddingToolServer<'_>) -> Result<ToolServer, StoreError> {
        self.add_with_client(adding, None)
    }

    pub(crate) fn add_with_client(
        &self,
        adding: &AddingToolServer<'_>,
        client: Option<&super::Binding<'_>>,
    ) -> Result<ToolServer, StoreError> {
        let AddingToolServer { id, name, url, auth, secret, project } = *adding;
        let auth = serde_json::to_string(auth)?;
        self.lasting(|tx| {
            let binding = client.map(|app| app.bind(tx)).transpose()?;
            let kind = if project.is_some() { ONLY } else { EVERY };
            tx.execute(
                "INSERT INTO tool_servers (id, name, url, auth, secret_file, projects, oauth_client) VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![id.as_str(), name.as_str(), url.as_str(), auth, secret.map(LoginFile::as_str), kind, binding],
            )?;
            if let Some(project) = project {
                let insert = "INSERT INTO project_tool_servers (project_id, server_id) VALUES (?, ?)";
                tx.execute(insert, [project.as_str(), id.as_str()])?;
            }
            Ok(row_of(tx, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?.0)
        })
    }

    /// `None` when it's all so already, or there's no such server. All of it is written at once, with the file, so a
    /// hub that stops leaves the server as it was or as it was edited. On disk before this returns, since the file
    /// before is let go of then.
    pub(crate) fn edit_tool_server(
        &self,
        id: &ToolServerId,
        editing: &EditingToolServer<'_>,
    ) -> Result<Option<ToolServer>, StoreError> {
        self.edit_with_client(id, editing, None)
    }

    pub(crate) fn edit_with_client(
        &self,
        id: &ToolServerId,
        editing: &EditingToolServer<'_>,
        client: Option<&super::Binding<'_>>,
    ) -> Result<Option<ToolServer>, StoreError> {
        let EditingToolServer { name, url, known_by } = *editing;
        let auth = known_by.map(|known_by| serde_json::to_string(known_by.auth)).transpose()?;
        let secret = known_by.and_then(|known_by| known_by.secret).map(LoginFile::as_str);
        self.lasting(|tx| {
            let binding = client.map(|app| app.bind(tx)).transpose()?;
            let update = "UPDATE tool_servers
                SET name = coalesce(?2, name), url = coalesce(?3, url), auth = coalesce(?4, auth),
                    secret_file = iif(?4 IS NULL, secret_file, ?5),
                    oauth_client = iif(?4 IS NULL, oauth_client, ?6)
                WHERE id = ?1 AND (name IS NOT coalesce(?2, name) OR url IS NOT coalesce(?3, url)
                    OR oauth_client IS NOT iif(?4 IS NULL, oauth_client, ?6)
                    OR auth IS NOT coalesce(?4, auth) OR secret_file IS NOT iif(?4 IS NULL, secret_file, ?5))";
            let (name, url) = (name.map(ToolServerName::as_str), url.map(ToolServerUrl::as_str));
            if tx.execute(update, params![id.as_str(), name, url, auth, secret, binding])? == 0 {
                if matches!(client, Some(super::Binding::New { .. })) {
                    return Err(rusqlite::Error::QueryReturnedNoRows);
                }
                return Ok(None);
            }
            Ok(row_of(tx, id)?.map(|(server, _)| server))
        })
    }

    /// `None` when it does already, or there's no such server.
    pub(crate) fn set_tool_server_auth(
        &self,
        id: &ToolServerId,
        auth: &ToolServerAuth,
    ) -> Result<Option<ToolServer>, StoreError> {
        let auth = serde_json::to_string(auth)?;
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let update = "UPDATE tool_servers SET auth = ?1 WHERE id = ?2 AND auth IS NOT ?1";
        if tx.execute(update, params![auth, id.as_str()])? == 0 {
            return Ok(None);
        }
        let changed = row_of(&tx, id)?.map(|(server, _)| server);
        tx.commit()?;
        Ok(changed)
    }

    /// Removes the server, whose secret the hub has let go of already. `None` when there was no such server.
    pub(crate) fn remove_tool_server(&self, id: &ToolServerId) -> Result<Option<Rev>, StoreError> {
        self.delete("tool_servers", id.as_str())
    }
}
