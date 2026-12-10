use std::cmp::Ordering;

use protocol::model::{
    DiffComment, HubSettings, Records, Repo, Session, ToolServer, Workspace, WorkspaceId, WorkspaceStatus,
};

use super::revisions::MADE;
use super::world::World;

impl World {
    pub fn records(&self) -> Records {
        Records {
            repos: self.repos_listed(),
            workspaces: self.workspaces_listed(true),
            sessions: in_order(&self.sessions, Session::oldest_first),
            comments: in_order(self.comments.values().flatten(), DiffComment::oldest_first),
            // As a hub starts out.
            hub_settings: Some(HubSettings {
                account_defaults: Some(self.account_defaults.clone()),
                keep_awake: true,
                allow_asked_in_full_access: Some(false),
                browser_on: Some(false),
                github: self.github.clone(),
                rev: MADE,
            }),
            accounts: self.accounts.clone(),
            // As the world has it, since the world's hub keeps nothing it's given.
            new_workspace_draft: self.new_workspace_draft.clone(),
            github_accounts: self.github_accounts.clone(),
            github_sign_ins: self.github_sign_ins.clone(),
            github_apps: self.github_apps.clone(),
            tool_servers: in_order(&self.tool_servers, ToolServer::by_name),
            terminals: self.terminals.iter().map(|(terminal, _)| terminal.clone()).collect(),
            model_lists: self.model_lists.clone(),
            hub_update: self.hub_update.clone(),
            // `following` lists these with them.
            observations: Vec::new(),
            rev: self.listed_at,
        }
    }

    pub(super) fn repos_listed(&self) -> Vec<Repo> {
        in_order(&self.repos, Repo::by_name)
    }

    pub(super) fn workspaces_listed(&self, include_archived: bool) -> Vec<Workspace> {
        let listed = self.workspaces.iter().filter(|w| include_archived || w.status != WorkspaceStatus::Archived);
        in_order(listed, Workspace::oldest_first)
    }

    pub(super) fn sessions_listed(&self, workspace: &WorkspaceId) -> Vec<Session> {
        let mut sessions =
            in_order(self.sessions.iter().filter(|s| &s.workspace_id == workspace), Session::oldest_first);
        for session in self.submissions.sessions_of(workspace) {
            if let Some(existing) = sessions.iter_mut().find(|s| s.id == session.id) {
                *existing = session;
            } else {
                sessions.push(session);
            }
        }
        sessions.sort_by(Session::oldest_first);
        sessions
    }

    pub(super) fn comments_listed(&self, workspace: &WorkspaceId) -> Vec<DiffComment> {
        in_order(self.comments.get(workspace).into_iter().flatten(), DiffComment::oldest_first)
    }
}

fn in_order<'a, T: Clone + 'a>(items: impl IntoIterator<Item = &'a T>, order: impl Fn(&T, &T) -> Ordering) -> Vec<T> {
    let mut listed: Vec<T> = items.into_iter().cloned().collect();
    listed.sort_by(order);
    listed
}
