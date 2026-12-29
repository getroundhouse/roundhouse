use client_core::mcp_oauth::Permissions;
use gpui_kit::{Context, Window};
use protocol::client::mcp_oauth::{Change, ClientSecret, Selection};

use super::{Action, Field, Kept, Screen};

fn field(value: &str, placeholder: &'static str, mask: bool, window: &mut Window, cx: &mut Context<Kept>) -> Field {
    let value = value.to_owned();
    Field::new(window, cx, |input| input.masked(mask).placeholder(placeholder).default_value(value), Kept::enter_oauth)
        .on_change(window, cx, |_, _, cx| cx.notify())
}

impl Kept {
    fn enter_oauth(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.oauth.screens.last(), Some(Screen::Details { .. } | Screen::Custom(_) | Screen::Edit { .. })) {
            self.oauth_action(Action::Confirm, window, cx);
        }
    }

    pub(in super::super) fn oauth_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.oauth.saving.is_some() || self.form.as_ref().is_some_and(|f| f.stands.is_waiting()) {
            return;
        }
        let state = &mut self.oauth;
        state.problem = None;
        let stack = &mut state.screens;
        match action {
            Action::Back => {
                stack.pop();
            }
            Action::Choose => stack.push(Screen::Choose),
            Action::Details => {
                let (name, id, secret) = match state.draft.as_ref().and_then(|d| d.client.as_ref()) {
                    Some(Selection::New { name, client_id, secret }) => {
                        (name.as_str(), client_id.as_str(), secret.as_ref().map_or("", ClientSecret::as_str))
                    }
                    _ => ("", "", ""),
                };
                let secret = field(secret, "Only if the service requires a secret", true, window, cx);
                let id = field(id, "", false, window, cx);
                let name = field(name, "Name in this project", false, window, cx);
                stack.push(Screen::Details { name, id, secret });
            }
            Action::Use(selection) => {
                if let Some(draft) = &mut state.draft {
                    draft.client = Some(selection);
                }
                stack.truncate(1);
            }
            Action::Permissions => {
                let Some(draft) = &state.draft else {
                    return;
                };
                let search = field("", "Search permissions or scopes", false, window, cx);
                stack.push(Screen::Permissions { search, scopes: Permissions::of(&draft.settings) });
            }
            Action::Custom => stack.push(Screen::Custom(field("", "Scope name", false, window, cx))),
            Action::Set(ids, on) => {
                if let Some(Screen::Permissions { scopes, .. }) = stack.last_mut() {
                    scopes.set(&ids, on);
                }
            }
            Action::Clients(issuer) => stack.push(Screen::Clients(issuer)),
            Action::Edit(client) => {
                let name = field(&client.name, "", false, window, cx);
                stack.push(Screen::Edit { client, name });
            }
            Action::Replace(client) => stack.push(Screen::Replace { client, secret: field("", "", true, window, cx) }),
            Action::Remove(app) => stack.push(Screen::Remove(app)),
            Action::Confirm => self.confirm_oauth(cx),
        }
        cx.notify();
    }

    fn confirm_oauth(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.oauth;
        let Some(screen) = state.screens.last() else {
            return;
        };
        if !screen.ready(cx) {
            return;
        }
        match screen {
            Screen::Settings => {
                if let Some(draft) = state.draft.clone().filter(client_core::mcp_oauth::Draft::ready) {
                    self.launch(Some(draft), cx);
                }
            }
            Screen::Details { name, id, secret } => {
                let Some(draft) = &mut state.draft else {
                    return;
                };
                let client_id = id.value(cx).trim().to_owned();
                if draft.settings.clients.iter().any(|c| c.registration.client_id == client_id) {
                    state.problem = Some("This client ID is already saved. Choose the existing client instead.".into());
                    return;
                }
                let secret = secret.filled(cx).then(|| ClientSecret::new(secret.value(cx)));
                draft.client = Some(Selection::New { name: name.value(cx).trim().to_owned(), client_id, secret });
                state.screens.truncate(1);
            }
            Screen::Custom(value) => state.add_custom(&value.value(cx)),
            Screen::Permissions { scopes, .. } => {
                if let Some(draft) = &mut state.draft {
                    if !draft.allows_defaults && scopes.chosen.is_empty() {
                        return;
                    }
                    draft.settings.selected.clone_from(&scopes.chosen);
                    draft.settings.offered.clone_from(&scopes.all);
                }
                state.screens.pop();
            }
            Screen::Edit { client, name } => {
                let app = client.clone();
                let change = Change::Rename(name.value(cx));
                self.manage(app, change, cx);
            }
            Screen::Replace { client, secret } => {
                let app = client.clone();
                let change =
                    Change::Replace { secret: ClientSecret::new(secret.value(cx)), confirmed: client.servers.clone() };
                self.manage(app, change, cx);
            }
            Screen::Remove(client) => {
                let app = client.clone();
                self.manage(app, Change::Remove, cx);
            }
            Screen::Choose | Screen::Providers | Screen::Clients(_) => {}
        }
    }
}

impl super::OAuth {
    fn add_custom(&mut self, typed: &str) {
        if let [.., Screen::Permissions { scopes, .. }, _] = self.screens.as_mut_slice() {
            match scopes.add(typed) {
                Ok(()) => {
                    self.screens.pop();
                }
                Err(why) => self.problem = Some(why.into()),
            }
        }
    }
}
