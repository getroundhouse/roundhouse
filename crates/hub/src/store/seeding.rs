//! Direct store seeding for tests that start an in-memory hub with pre-populated accounts, GitHub records, settings,
//! and tool servers without driving interactive OAuth or CLI flows.

use protocol::model::{
    Account, AccountDefault, Choice, GithubAccount, GithubApp, GithubSettings, GithubSignIn, NewWorkspaceDraft,
    OptionPlace, Proposal, ProposalOption, ProposalQuestion, Proposed, Repo, RepoId, RepoOrigin, Response,
    ResponseSummary, Round, SessionId, ToolServer, ToolUseId, Wait, WorkspaceId,
};
use rusqlite::params;

use super::{Store, StoreError, lock, text_of};
use crate::login_files::LoginFile;

impl Store {
    /// Inserts a repository with its exact origin, link, and timestamp, with `url_to_read = 0`.
    pub fn seed_repo(&self, repo: &Repo) -> Result<(), StoreError> {
        let (path, url) = match &repo.origin {
            RepoOrigin::Linked { path, url } => (Some(path.as_str()), Some(url.as_str())),
            RepoOrigin::Checkout { path } => (Some(path.as_str()), None),
            RepoOrigin::Remote { url } => (None, Some(url.as_str())),
            RepoOrigin::Unknown => (None, None),
        };
        let link = repo.link.link().map(serde_json::to_string).transpose()?;
        let conn = lock(&self.writer);
        conn.execute(
            "INSERT INTO repos (id, name, path, url, url_to_read, link, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6)
             ON CONFLICT (id) DO UPDATE SET
                 name = excluded.name,
                 path = excluded.path,
                 url = excluded.url,
                 url_to_read = 0,
                 link = excluded.link,
                 created_at_ms = excluded.created_at_ms",
            params![repo.id.as_str(), repo.name, path, url, link, repo.created_at_ms],
        )?;
        Ok(())
    }

    /// Inserts a proposal, its earlier revision summaries, and its current revision.
    pub fn seed_proposal(&self, proposal: &Proposal) -> Result<(), StoreError> {
        let withdrawn = proposal.withdrawn.as_ref().map(serde_json::to_string).transpose()?;
        let current = &proposal.current;
        let proposed = serde_json::to_string(&current.proposed)?;
        let images = (!current.images.is_empty()).then(|| serde_json::to_string(&current.images)).transpose()?;
        let changed = (!current.changed.is_empty()).then_some(current.changed.as_str());
        let response = current.response.as_ref().map(serde_json::to_string).transpose()?;
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO proposals (id, workspace_id, session_id, ask_key, created_at_ms, withdrawn)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                proposal.id.as_str(),
                proposal.workspace_id.as_str(),
                proposal.session_id.as_str(),
                format!("seeded-{}", proposal.id),
                proposal.created_at_ms,
                withdrawn,
            ],
        )?;
        for earlier in proposal.revisions.iter().filter(|rev| rev.number != current.number) {
            let (earlier_proposed, earlier_response) = reconstruct_earlier(earlier, &current.proposed);
            let earlier_proposed = serde_json::to_string(&earlier_proposed)?;
            let earlier_response = earlier_response.as_ref().map(serde_json::to_string).transpose()?;
            tx.execute(
                "INSERT INTO proposal_revisions
                     (proposal_id, number, call, proposed, made_at_ms, images, changed, response)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL, ?6)",
                params![
                    proposal.id.as_str(),
                    earlier.number.0,
                    earlier.call.as_ref().map(ToolUseId::as_str),
                    earlier_proposed,
                    earlier.made_at_ms,
                    earlier_response,
                ],
            )?;
        }
        tx.execute(
            "INSERT INTO proposal_revisions
                 (proposal_id, number, call, proposed, made_at_ms, images, changed, response)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                proposal.id.as_str(),
                current.number.0,
                current.call.as_ref().map(ToolUseId::as_str),
                proposed,
                current.made_at_ms,
                images,
                changed,
                response,
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Inserts a wait directly into the `waits` table with its exact watch and end fields.
    pub fn seed_wait(&self, wait: &Wait) -> Result<(), StoreError> {
        let watch = wait.watch.as_ref().map(serde_json::to_string).transpose()?;
        lock(&self.writer).execute(
            "INSERT INTO waits
                 (id, session_id, workspace_id, number, call, until, started_at_ms, ended_at_ms, ended, watch)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                wait.id.as_str(),
                wait.session_id.as_str(),
                wait.workspace_id.as_str(),
                wait.number,
                wait.call.as_ref().map(ToolUseId::as_str),
                text_of(&wait.until),
                wait.started_at_ms,
                wait.ended.map(|ended| ended.at_ms),
                wait.ended.map(|ended| text_of(&ended.how)),
                watch,
            ],
        )?;
        Ok(())
    }

    /// Restores exact `user_active_at_ms` timestamps after seeding sessions and events.
    pub fn seed_activity(
        &self,
        workspaces: &[(&WorkspaceId, Option<i64>)],
        sessions: &[(&SessionId, Option<i64>)],
    ) -> Result<(), StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        for (id, at_ms) in workspaces {
            tx.execute("UPDATE workspaces SET user_active_at_ms = ?1 WHERE id = ?2", params![at_ms, id.as_str()])?;
        }
        for (id, at_ms) in sessions {
            tx.execute("UPDATE sessions SET user_active_at_ms = ?1 WHERE id = ?2", params![at_ms, id.as_str()])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Seeds the new-workspace draft directly (including any attached file metadata).
    pub fn seed_new_workspace_draft(&self, draft: &NewWorkspaceDraft) -> Result<(), StoreError> {
        for file in &draft.files {
            self.add_new_workspace_draft_file(file)?;
        }
        let encoded = serde_json::to_string(draft)?;
        lock(&self.writer).execute("UPDATE new_workspace_draft SET draft = ?1 WHERE id = 1", params![encoded])?;
        Ok(())
    }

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

    pub(crate) fn seed_account_default(&self, default: &AccountDefault) -> Result<(), StoreError> {
        let conn = lock(&self.writer);
        conn.execute(
            "INSERT INTO account_defaults (agent, account_id, automatic) VALUES (?1, ?2, ?3)
             ON CONFLICT (agent) DO UPDATE SET account_id = excluded.account_id, automatic = excluded.automatic",
            params![text_of(&default.agent), default.account.as_str(), default.automatic],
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
        projects: Option<&[RepoId]>,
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
            for repo_id in projects {
                tx.execute(
                    "INSERT INTO project_tool_servers (repo_id, server_id) VALUES (?1, ?2)",
                    [repo_id.as_str(), server.id.as_str()],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

fn reconstruct_earlier(
    earlier: &protocol::model::RevisionSummary,
    fallback: &Proposed,
) -> (Proposed, Option<Response>) {
    match &earlier.response {
        Some(ResponseSummary::AnotherRound { note, at_ms }) => {
            (fallback.clone(), Some(Response::AnotherRound(Round { note: note.clone(), at_ms: *at_ms })))
        }
        Some(ResponseSummary::Chose { chosen, note, at_ms }) => {
            let questions = chosen
                .iter()
                .map(|c| ProposalQuestion {
                    header: c.header.clone(),
                    text: c.header.clone(),
                    details: String::new(),
                    options: vec![ProposalOption {
                        label: c.label.clone(),
                        description: String::new(),
                        body: String::new(),
                        letter: Some(c.letter),
                    }],
                    recommended: None,
                })
                .collect();
            let proposed = Proposed { title: fallback.title.clone(), context: String::new(), questions };
            let response = Response::Chose(Choice {
                chosen: vec![OptionPlace(0); chosen.len()],
                note: note.clone(),
                at_ms: *at_ms,
            });
            (proposed, Some(response))
        }
        Some(ResponseSummary::Unknown) => (fallback.clone(), Some(Response::Unknown)),
        None => (fallback.clone(), None),
    }
}
