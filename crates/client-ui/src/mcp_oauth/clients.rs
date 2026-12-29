use client_core::mcp_oauth::{Draft, GOOGLE, description, provider, saved};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{Div, ParentElement as _, Styled as _, div};
use look::{ButtonKind, CardKind, CardWidth, Dialog, Space, Typeset as _};
use protocol::client::mcp_oauth::{Selection, Setup};

use super::Action;
use super::dialog::{Field, View, field};
use super::parts::{client_label, hint, id_preview, redirect, row};

fn automatic(setup: Setup) -> (&'static str, Option<&'static str>) {
    match setup {
        Setup::ClientDocument => ("Provided by Roundhouse", Some("https://getroundhouse.dev/oauth/client.json")),
        Setup::Dynamic => ("Roundhouse will register a client when you sign in.", None),
        Setup::Registered => ("A registered client is required.", None),
    }
}

impl View<'_> {
    fn registration(&self, draft: &Draft) -> Div {
        let (window, cx) = (self.window, self.cx);
        let settings = &draft.settings;
        let (note, id) = match &draft.client {
            Some(Selection::New { name, client_id, .. }) => (name.clone(), Some(client_id.as_str())),
            Some(Selection::Saved { client_id, .. }) => {
                (draft.selected().map_or_default(|s| s.name.clone()), Some(client_id.as_str()))
            }
            None if !settings.clients.is_empty() => (format!("{} clients available", settings.clients.len()), None),
            None | Some(Selection::Automatic) => {
                let (name, id) = automatic(settings.setup);
                (name.to_owned(), id)
            }
        };
        let label = v_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::XSmall)
            .child(div().emphasis().child(format!("{} OAuth client", provider(&settings.issuer))))
            .child(hint(note, window, cx))
            .children(id.map(|value| id_preview(value, window, cx)));
        let (action, text) = match &draft.client {
            None if settings.clients.is_empty() => (Action::Details, "Add…"),
            None => (Action::Choose, "Choose…"),
            Some(Selection::New { .. }) if !settings.clients.is_empty() || settings.setup != Setup::Registered => {
                (Action::Choose, "Edit…")
            }
            Some(Selection::New { .. }) => (Action::Details, "Edit…"),
            Some(Selection::Automatic | Selection::Saved { .. }) => (Action::Choose, "Edit…"),
        };
        h_flex().flex_1().min_w_0().gap(Space::Medium).child(label).child(self.button(
            "oauth-client",
            ButtonKind::Outlined,
            text,
            action,
        ))
    }

    fn permission_summary(&self, draft: &Draft) -> Div {
        let settings = &draft.settings;
        let count = settings.offered.len();
        let (what, action) = match settings.selected.as_slice() {
            [] if draft.allows_defaults => ("Service defaults".into(), "Edit…"),
            [] => (format!("{count} available"), "Choose…"),
            [only] => (description(&settings.issuer, only).to_owned(), "Edit…"),
            many => (format!("{} of {count} selected", many.len()), "Edit…"),
        };
        let text = v_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::XSmall)
            .child(div().emphasis().child(format!("{} permissions", draft.target.name)))
            .child(hint(what, self.window, self.cx));
        h_flex().flex_1().min_w_0().gap(Space::Medium).child(text).child(self.button(
            "oauth-permissions",
            ButtonKind::Outlined,
            action,
            Action::Permissions,
        ))
    }

    pub(super) fn summary(&self, draft: &Draft) -> Dialog {
        let (window, cx) = (self.window, self.cx);
        let card = look::card(CardKind::Inset, CardWidth::Fills)
            .child(row(Lucide::KeyRound, self.registration(draft), window, cx))
            .rule()
            .child(row(Lucide::ListChecks, self.permission_summary(draft), window, cx));
        let address = |label: &'static str, value: &str| {
            h_flex()
                .justify_between()
                .gap(Space::Small)
                .child(hint(label, window, cx))
                .child(hint(value.to_string(), window, cx).min_w_0())
        };
        let action = if draft.target.existing.is_some() {
            "Sign in again"
        } else if draft.selected().is_some() {
            "Use client and sign in"
        } else {
            "Sign in"
        };
        let dialog = look::dialog(format!("OAuth settings for {}", draft.target.name)).child(card).child(
            v_flex()
                .gap(Space::XSmall)
                .child(address("MCP server", &draft.target.url))
                .child(address("OAuth issuer", &draft.settings.issuer)),
        );
        if self.saving {
            return dialog.closes(crate::mcp_catalog::cancel()).confirms(crate::mcp_catalog::checking());
        }
        dialog
            .answer(self.button("oauth-back", ButtonKind::Quiet, "Back", Action::Back))
            .confirms(self.confirm(action, !draft.ready()))
    }

    pub(super) fn details(&self, draft: &Draft, name: &Field, id: &Field, secret: &Field) -> Dialog {
        let (window, cx) = (self.window, self.cx);
        look::dialog(format!("Client details for {}", draft.target.name))
            .lead(if draft.settings.issuer == GOOGLE {
                "If Google asks for a redirect URI, copy it below. Client name is local to this project. Google shows the \
                 app name from Google Auth Platform → Branding."
            } else {
                "Enter the details of an app you registered. If the service asks for a redirect URI, copy it below."
            })
            .child(
                v_flex()
                    .gap(Space::Small)
                    .child(
                        h_flex()
                            .justify_between()
                            .child(hint("OAuth issuer", window, cx))
                            .child(draft.settings.issuer.clone()),
                    )
                    .child(redirect(window, cx)),
            )
            .child(field("Client name", "oauth-name", name))
            .child(field("Client ID", "oauth-id", id))
            .child(field("Client secret", "oauth-secret", secret))
            .answer(self.cancel())
            .confirms(self.confirm("Done", false))
    }

    pub(super) fn choose(&self, draft: &Draft) -> Dialog {
        let (window, cx) = (self.window, self.cx);
        let settings = &draft.settings;
        let mut card = look::card(CardKind::Inset, CardWidth::Fills);
        let automatic_allowed = settings.setup != Setup::Registered;
        let choice = |label: Div, index: usize, selection: Selection| {
            let row = h_flex().gap(Space::Medium).child(label);
            if draft.client.as_ref() == Some(&selection) {
                row.child(hint("Selected", window, cx))
            } else {
                row.child(self.button(
                    format!("oauth-use-{index}"),
                    ButtonKind::Outlined,
                    "Use",
                    Action::Use(selection),
                ))
            }
        };
        if automatic_allowed {
            let (label, id) = automatic(settings.setup);
            let label = v_flex()
                .flex_1()
                .gap(Space::XSmall)
                .children(id.map(|id| div().typeset_code(window, cx).child(id)))
                .child(hint(label, window, cx));
            card = card.child(choice(label, settings.clients.len(), Selection::Automatic));
        }
        for (index, app) in settings.clients.iter().enumerate() {
            if index > 0 || automatic_allowed {
                card = card.rule();
            }
            let label = client_label(&app.name, app.servers.len(), &app.registration.client_id, window, cx);
            card = card.child(choice(label, index, saved(app)));
            if draft.selected() == Some(app) && app.has_secret {
                card = card.rule().child(self.saved_secret(app));
            }
        }
        look::dialog(format!("OAuth client for {}", draft.target.name))
            .child(card)
            .start(self.button("oauth-enter", ButtonKind::Borderless, "Enter client details…", Action::Details))
            .answer(self.cancel())
    }
}
