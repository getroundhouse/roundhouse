use std::collections::BTreeMap;

use client_core::mcp_oauth::provider;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{Div, ParentElement as _, SharedString, Styled as _, div};
use look::{ButtonKind, CardKind, CardWidth, Dialog, IconSize, IconSizing as _, RowSize, Space, Typeset as _};
use protocol::client::mcp_oauth::Saved;
use protocol::model::ToolServerId;

use super::Action;
use super::dialog::{Field, View, field};
use super::parts::{client_label, full_id, hint, saved_secret};

impl View<'_> {
    pub(super) fn providers(&self) -> Dialog {
        let (window, cx) = (self.window, self.cx);
        let dialog = look::dialog(format!("OAuth clients in {}", self.project)).closes(self.close());

        if self.loading {
            return dialog.lead("Loading clients…");
        }
        if self.problem.is_some() {
            return dialog;
        }
        if self.clients.is_empty() {
            return dialog.lead("There are no saved OAuth clients in this project.");
        }
        let mut counts = BTreeMap::new();
        for app in self.clients {
            *counts.entry(&app.registration.issuer).or_insert(0usize) += 1;
        }
        let mut list = look::card(CardKind::Inset, CardWidth::Fills);
        for (i, (issuer, n)) in counts.into_iter().enumerate() {
            let name = provider(issuer).to_owned();
            let domain = issuer.strip_prefix("https://").unwrap_or(issuer);
            let count = if n == 1 { "1 client".into() } else { format!("{n} clients") };
            let label = v_flex()
                .flex_1()
                .min_w_0()
                .gap(Space::XSmall)
                .child(div().emphasis().child(name.clone()))
                .child(hint(domain.to_owned(), window, cx));
            let next = Icon::new(Lucide::ChevronRight)
                .sized(IconSize::Regular, window)
                .text_color(look::colors(cx).text_muted);
            let row = h_flex().flex_1().gap(Space::Medium).child(label).child(hint(count, window, cx)).child(next);
            if i > 0 {
                list = list.rule();
            }
            list = list.child(
                look::list_row(SharedString::from(format!("oauth-provider-{i}")), RowSize::Large)
                    .link(name)
                    .wraps()
                    .child(row)
                    .on_click(self.press(Action::Clients(issuer.clone()))),
            );
        }
        dialog.child(list)
    }

    pub(super) fn clients(&self, issuer: &str) -> Dialog {
        let mut card = look::card(CardKind::Inset, CardWidth::Fills);
        for (index, client) in self.clients.iter().filter(|c| c.registration.issuer == issuer).enumerate() {
            if index > 0 {
                card = card.rule();
            }
            let label =
                client_label(&client.name, client.servers.len(), &client.registration.client_id, self.window, self.cx);
            let edit =
                self.button(format!("oauth-edit-{index}"), ButtonKind::Outlined, "Edit…", Action::Edit(client.clone()));
            card = card.child(h_flex().gap(Space::Medium).child(label).child(edit));
        }
        look::dialog(format!("{} OAuth clients", provider(issuer)))
            .lead(issuer.to_owned())
            .child(card)
            .start(self.button("oauth-back", ButtonKind::Borderless, "Back", Action::Back).icon(Lucide::ArrowLeft))
            .closes(self.close())
    }

    fn identity(&self, app: &Saved) -> Div {
        v_flex()
            .gap(Space::Medium)
            .child(
                v_flex()
                    .gap(Space::XSmall)
                    .child(hint("OAuth issuer", self.window, self.cx))
                    .child(app.registration.issuer.clone()),
            )
            .child(full_id(&app.registration.client_id, self.window, self.cx))
    }

    pub(super) fn saved_secret(&self, app: &Saved) -> Div {
        let replace =
            self.button("oauth-replace", ButtonKind::Outlined, "Replace secret…", Action::Replace(app.clone()));
        saved_secret(replace, self.window, self.cx)
    }

    pub(super) fn editor(&self, app: &Saved, name: &Field) -> Dialog {
        let mut dialog = look::dialog(format!("Edit {}", app.name))
            .child(field("Client name", "oauth-name", name))
            .child(self.identity(app));
        if app.has_secret {
            dialog = dialog.child(self.saved_secret(app));
        }
        let in_use = !app.servers.is_empty();
        let explanation = if in_use {
            "You can’t remove this client while it’s in use.".into()
        } else {
            format!("No servers in {} use this client.", self.project)
        };
        dialog
            .child(hint(explanation, self.window, self.cx))
            .start(
                self.button("oauth-remove", ButtonKind::Borderless, "Remove client…", Action::Remove(app.clone()))
                    .off(in_use),
            )
            .answer(self.cancel())
            .confirms(self.confirm("Save", false))
    }

    pub(super) fn removal(&self, app: &Saved) -> Dialog {
        let provider = provider(&app.registration.issuer);
        let lead = format!(
            "No servers use this client. Roundhouse will forget its saved details. The app will stay registered with {provider}."
        );
        look::dialog(format!("Remove {} from {}?", app.name, self.project))
            .lead(lead)
            .child(self.identity(app))
            .answer(self.cancel())
            .confirms(self.confirm_kind("Remove client", false, ButtonKind::Removes))
            .careful()
    }

    pub(super) fn replace(&self, app: &Saved, secret: &Field) -> Dialog {
        let mut dialog = look::dialog(format!("Replace the secret for {}?", app.name));
        if let Some(lead) = applies_to(&app.servers, self.draft.map(|d| &d.target.server)) {
            dialog = dialog.lead(lead);
        }
        dialog
            .child(self.identity(app))
            .child(field("New client secret", "oauth-replacement", secret))
            .answer(self.cancel())
            .confirms(self.confirm("Replace secret", false))
            .careful()
    }
}

fn applies_to(servers: &[ToolServerId], current: Option<&ToolServerId>) -> Option<String> {
    let here = current.is_some_and(|id| servers.contains(id));
    let count = servers.len() - usize::from(here);
    match (here, count) {
        (_, 0) => None,
        (true, 1) => Some("This also replaces the secret for one other server.".into()),
        (true, n) => Some(format!("This also replaces the secret for {n} other servers.")),
        (false, 1) => Some("One server uses this client.".into()),
        (false, n) => Some(format!("This replaces the secret for {n} servers.")),
    }
}

#[test]
fn replacement_counts_only_other_servers_when_the_current_one_uses_the_client() {
    let servers: Vec<ToolServerId> = (0..10).map(|i| i.to_string().into()).collect();
    let current = Some(&servers[0]);

    assert_eq!(applies_to(&[], None), None);
    assert_eq!(applies_to(&servers[..1], current), None);
    assert_eq!(applies_to(&servers[..1], None).as_deref(), Some("One server uses this client."));
    assert_eq!(
        applies_to(&servers[..2], current).as_deref(),
        Some("This also replaces the secret for one other server.")
    );
    assert_eq!(applies_to(&servers, current).as_deref(), Some("This also replaces the secret for 9 other servers."));
    assert_eq!(applies_to(&servers, None).as_deref(), Some("This replaces the secret for 10 servers."));
    assert_eq!(applies_to(&servers, Some(&"new".into())), applies_to(&servers, None));
}
