use std::borrow::Borrow;

use client_core::mcp_oauth::Permissions;
use gpui_kit::App;
use protocol::client::mcp_oauth::{Saved, Selection};

use super::dialog::Field;

pub enum Screen<F = Field> {
    Settings,
    Choose,
    Details { name: F, id: F, secret: F },
    Permissions { search: F, scopes: Permissions },
    Custom(F),
    Providers,
    Clients(String),
    Edit { client: Saved, name: F },
    Replace { client: Saved, secret: F },
    Remove(Saved),
}

#[derive(Clone)]
pub enum Action {
    Back,
    Choose,
    Details,
    Use(Selection),
    Permissions,
    Custom,
    Set(Vec<String>, bool),
    Clients(String),
    Edit(Saved),
    Replace(Saved),
    Remove(Saved),
    Confirm,
}

impl<F: Borrow<Field>> Screen<F> {
    pub fn ready(&self, cx: &App) -> bool {
        let filled = |field: &F| !field.borrow().read(cx).value().trim().is_empty();
        match self {
            Self::Details { name, id, .. } => filled(name) && filled(id),
            Self::Edit { client, name } => filled(name) && name.borrow().read(cx).value().trim() != client.name,
            Self::Replace { secret, .. } | Self::Custom(secret) => filled(secret),
            Self::Remove(app) => app.servers.is_empty(),
            Self::Settings | Self::Permissions { .. } => true,
            Self::Choose | Self::Providers | Self::Clients(_) => false,
        }
    }
}
