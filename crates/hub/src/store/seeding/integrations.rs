use protocol::model::{
    Account, GithubAccount, GithubApp, GithubSettings, GithubSignIn, Project, ProjectId, ToolServer, ToolServerId,
};
use rusqlite::params;

use super::super::{Store, StoreError, lock, text_of};
use crate::login_files::LoginFile;

impl Store {
    pub(crate) fn seed_account(&self, account: &Account, login_file: Option<&LoginFile>) -> Result<(), StoreError> {
        let held = account.held_login;
        let conn = lock(&self.writer);
        conn.execute(
            "INSERT INTO accounts
                 (id, name, login_agent, login_file, login_connected_at_ms, login_ends_at_ms, used_at_ms, reserve_percent)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (id) DO UPDATE SET
                 name = excluded.name,
                 login_agent = excluded.login_agent,
                 login_file = excluded.login_file,
                 login_connected_at_ms = excluded.login_connected_at_ms,
                 login_ends_at_ms = excluded.login_ends_at_ms,
                 used_at_ms = excluded.used_at_ms,
                 reserve_percent = excluded.reserve_percent",
            params![
                account.id.as_str(),
                account.name.as_deref(),
                account.login_agent.as_ref().map(text_of),
                login_file.map(LoginFile::as_str),
                held.map(|held| held.connected_at_ms),
                held.and_then(|held| held.ends_at_ms),
                account.used_at_ms,
                account.reserve.map(protocol::model::Reserve::percent),
            ],
        )?;
        Ok(())
    }

    pub(crate) fn seed_github_settings(&self, settings: &GithubSettings) -> Result<(), StoreError> {
        let sent = settings.sent.as_ref().map(serde_json::to_string).transpose()?;
        let left = serde_json::to_string(&settings.left_to_machine)?;
        let set_up = serde_json::to_string(&settings.set_up)?;
        let conn = lock(&self.writer);
        conn.execute(
            "UPDATE hub_settings
             SET github_account_id = ?1, github_sent = ?2, github_left_to_machine = ?3, github_set_up = ?4
             WHERE id = 1",
            params![settings.account.as_ref().map(protocol::model::GithubAccountId::as_str), sent, left, set_up],
        )?;
        Ok(())
    }

    pub(crate) fn seed_github_account(
        &self,
        account: &GithubAccount,
        login_file: Option<&LoginFile>,
    ) -> Result<(), StoreError> {
        let held = account.held_login;
        let inst = account.installation.as_ref();
        let conn = lock(&self.writer);
        conn.execute(
            "INSERT INTO github_accounts
                 (id, user_id, login_kind, login_file, login_connected_at_ms, login_ends_at_ms, login_needs_sign_in,
                  app_id, installation_id, installed_on_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (id) DO UPDATE SET
                 user_id = excluded.user_id,
                 login_kind = excluded.login_kind,
                 login_file = excluded.login_file,
                 login_connected_at_ms = excluded.login_connected_at_ms,
                 login_ends_at_ms = excluded.login_ends_at_ms,
                 login_needs_sign_in = excluded.login_needs_sign_in,
                 app_id = excluded.app_id,
                 installation_id = excluded.installation_id,
                 installed_on_id = excluded.installed_on_id",
            params![
                account.id.as_str(),
                account.user.id.get(),
                held.map(|held| text_of(&held.how)),
                login_file.map(LoginFile::as_str),
                held.map(|held| held.connected_at_ms),
                held.and_then(|held| held.ends_at_ms),
                held.is_some_and(|held| held.needs_sign_in),
                inst.map(|inst| inst.app.get()),
                inst.map(|inst| inst.id.get()),
                inst.map(|inst| inst.on.id.get()),
            ],
        )?;
        Ok(())
    }

    pub(crate) fn seed_github_app(&self, app: &GithubApp, key_file: &LoginFile) -> Result<(), StoreError> {
        let conn = lock(&self.writer);
        conn.execute(
            "INSERT INTO github_apps (id, key_file, made_from) VALUES (?1, ?2, ?3)
             ON CONFLICT (id) DO UPDATE SET key_file = excluded.key_file",
            params![app.id.get(), key_file.as_str(), format!("seeded-{}", app.id.get())],
        )?;
        Ok(())
    }

    pub(crate) fn seed_github_sign_in(&self, sign_in: &GithubSignIn) -> Result<(), StoreError> {
        let status = serde_json::to_string(&sign_in.status)?;
        let conn = lock(&self.writer);
        conn.execute(
            "INSERT INTO github_sign_ins (id, status) VALUES (?1, ?2)
             ON CONFLICT (id) DO UPDATE SET status = excluded.status",
            params![sign_in.id.as_str(), status],
        )?;
        Ok(())
    }

    /// `projects: None` attaches the server to every project (`projects = 'every'`); `Some(ids)` limits it to `ids`.
    pub(crate) fn seed_tool_server(
        &self,
        server: &ToolServer,
        secret_file: Option<&LoginFile>,
        projects: Option<&[ProjectId]>,
    ) -> Result<(), StoreError> {
        let auth = serde_json::to_string(&server.auth)?;
        let kind = if projects.is_some() { "only" } else { "every" };
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO tool_servers (id, name, url, auth, secret_file, projects) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (id) DO UPDATE SET
                 name = excluded.name,
                 url = excluded.url,
                 auth = excluded.auth,
                 secret_file = excluded.secret_file,
                 projects = excluded.projects",
            params![
                server.id.as_str(),
                server.name.as_str(),
                server.url.as_str(),
                auth,
                secret_file.map(LoginFile::as_str),
                kind,
            ],
        )?;
        tx.execute("DELETE FROM project_tool_servers WHERE server_id = ?", [server.id.as_str()])?;
        if let Some(projects) = projects {
            for project_id in projects {
                tx.execute(
                    "INSERT INTO project_tool_servers (project_id, server_id) VALUES (?1, ?2)",
                    [project_id.as_str(), server.id.as_str()],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Scopes `project_id` to `servers` in `project_tool_servers` (marking those servers `only` if needed) and returns
    /// the updated [`Project`] with its bumped revision.
    pub(crate) fn seed_project_tool_servers(
        &self,
        project_id: &ProjectId,
        servers: &[ToolServerId],
    ) -> Result<Project, StoreError> {
        {
            let mut conn = lock(&self.writer);
            let tx = conn.transaction()?;
            tx.execute("UPDATE tool_servers SET projects = 'only' WHERE projects = 'every'", [])?;
            tx.execute("DELETE FROM project_tool_servers WHERE project_id = ?", [project_id.as_str()])?;
            for server_id in servers {
                tx.execute(
                    "INSERT INTO project_tool_servers (project_id, server_id) VALUES (?1, ?2)",
                    [project_id.as_str(), server_id.as_str()],
                )?;
            }
            tx.execute("UPDATE projects SET rev = rev WHERE id = ?", [project_id.as_str()])?;
            tx.commit()?;
        }
        self.get_project(project_id)
    }
}
