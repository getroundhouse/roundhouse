use protocol::client::mcp_oauth::{Begin, Review, Saved, Selection, Settings, Setup, Target};
use protocol::model::ToolSignInId;

use super::words::problem;

/// An existing server can be signing in for the first time when it switches from a key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    New,
    Again,
}

#[derive(Clone)]
pub struct Draft {
    pub target: Target,
    pub allows_defaults: bool,
    pub settings: Settings,
    pub client: Option<Selection>,
}

pub fn provider(issuer: &str) -> &str {
    match issuer {
        "https://accounts.google.com" => "Google",
        "https://mcp.slack.com" => "Slack",
        "https://mcp.notion.com" => "Notion",
        _ => issuer.strip_prefix("https://").unwrap_or(issuer),
    }
}

pub fn saved(app: &Saved) -> Selection {
    Selection::Saved { client_id: app.registration.client_id.clone(), revision: app.revision }
}

fn choose(settings: &Settings) -> Option<Selection> {
    if let Some(id) = &settings.current {
        return settings.clients.iter().find(|c| c.registration.client_id == *id).map(saved);
    }
    if settings.setup != Setup::Registered {
        return Some(Selection::Automatic);
    }
    if let [only] = settings.clients.as_slice() { Some(saved(only)) } else { None }
}

impl Draft {
    pub fn reviewed(target: Target, review: Review, connection: Connection) -> Result<Self, String> {
        let mut settings = match review {
            Review::Settings(settings) => settings,
            Review::Failed(why) => return Err(problem(why).into()),
            Review::NoSignIn => {
                return Err("This server has no sign-in. Choose None to connect without signing in.".into());
            }
            Review::NoPkce => {
                return Err("This service doesn’t advertise S256 PKCE. Roundhouse can’t sign in safely.".into());
            }
            Review::Unverified => {
                return Err(
                    "Roundhouse couldn’t verify the OAuth issuer. Check the server URL or contact the service.".into(),
                );
            }
        };
        let client = choose(&settings);
        let allows_defaults = settings.offered.is_empty() && settings.required.is_empty();
        for id in settings.required.iter().chain(&settings.selected) {
            if !settings.offered.contains(id) {
                settings.offered.push(id.clone());
            }
        }
        if connection == Connection::New {
            settings.selected.clone_from(&settings.offered);
        }
        Ok(Self { target, allows_defaults, settings, client })
    }

    pub fn registration_required(&mut self) {
        self.settings.setup = Setup::Registered;
        self.client = choose(&self.settings);
    }

    pub fn ready(&self) -> bool {
        self.client.is_some() && (self.allows_defaults || !self.settings.selected.is_empty())
    }

    pub fn supplied(&self) -> bool {
        matches!(self.client, Some(Selection::Saved { .. } | Selection::New { .. }))
    }

    pub fn selected(&self) -> Option<&Saved> {
        let Some(Selection::Saved { client_id, .. }) = &self.client else { return None };
        self.settings.clients.iter().find(|c| c.registration.client_id == *client_id)
    }

    pub fn begin(&self, id: ToolSignInId, redirect: String) -> Option<Begin> {
        Some(Begin {
            id,
            target: self.target.clone(),
            issuer: self.settings.issuer.clone(),
            client: self.client.clone()?,
            scopes: self.settings.selected.clone(),
            redirect,
        })
    }

    pub fn refresh(&mut self, list: &[Saved]) {
        self.settings.clients =
            list.iter().filter(|c| c.registration.issuer == self.settings.issuer).cloned().collect();
        if matches!(self.client, Some(Selection::Saved { .. })) {
            self.client = self.selected().map(saved);
        }
    }
}
