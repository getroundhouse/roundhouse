use gpui_kit::component::v_flex;
use gpui_kit::{Anchor, App, Div, Entity, ParentElement as _, Styled as _, Window, px};
use look::Space;
use protocol::client::machines::{ChangeMachine, MachineChange};
use protocol::model::{ConfiguredProvider, ImageState, ProviderName};
use protocol::provider::Feature;

use super::super::{Within, layout, provider_rows};
use super::providers::Providers;
use super::{builds, sizing};

#[derive(Default)]
struct Selection {
    saving: bool,
    error: Option<String>,
}

impl Providers {
    pub(super) fn list(
        &self,
        selection: &Entity<Option<ProviderName>>,
        within: &Within,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let state = window.use_keyed_state(format!("preferred-{}", self.project.id), cx, |_, _| Selection::default());
        let wide = within.width >= px(570.0);
        let mut rows = v_flex().child(provider_rows::headings(true, wide, window, cx));
        let available = self.available();
        if available.is_empty() {
            rows = rows.child(look::nothing_to_show("No providers available"));
        }
        for provider in available {
            let selection = selection.clone();
            let name = provider.name.clone();
            rows = rows.child(provider_rows::row(
                &self.records,
                provider,
                self.summary(provider),
                wide,
                window,
                cx,
                move |_, _, cx| {
                    selection.update(cx, |chosen, cx| {
                        *chosen = Some(name.clone());
                        cx.notify();
                    });
                },
            ));
        }
        let header = v_flex()
            .gap(Space::Small)
            .child(layout::header("Machines", within.hub_link("manage-providers", None), window))
            .child(self.default_row(&state, window, cx));
        v_flex()
            .gap(Space::XXLarge)
            .child(header)
            .children(state.read(cx).error.clone().map(|error| look::banner(look::BannerKind::Error).child(error)))
            .child(rows)
    }

    fn available(&self) -> Vec<&ConfiguredProvider> {
        provider_rows::ordered(self.records.providers())
            .into_iter()
            .filter(|p| p.available_to(&self.project.id))
            .collect()
    }

    fn summary(&self, provider: &ConfiguredProvider) -> (String, &'static str) {
        let name = &provider.name;
        let saved = self.project.machines.get(name);
        let size = saved
            .and_then(|m| m.size)
            .or_else(|| provider.settings.as_ref()?.size(saved.and_then(|m| m.preset.as_deref())));
        let size = if name.is_local() { "Host resources".into() } else { sizing::label(size) };
        let image = if self.offers(name, Feature::BaseImages) {
            self.project
                .images
                .iter()
                .find(|build| {
                    build.provider == *name && !matches!(build.state, ImageState::Removed | ImageState::Available)
                })
                .map_or("Not built", |build| {
                    if build.state == ImageState::Current { "Ready" } else { builds::state(build.state) }
                })
        } else if name.is_local() || provider.status == protocol::model::ProviderStatus::Connected {
            "No image"
        } else {
            "Unknown"
        };
        (size, image)
    }

    fn default_row(&self, state: &Entity<Selection>, window: &Window, cx: &App) -> Div {
        let providers = self.available();
        let preferred = self.project.preferred_provider();
        let default = providers.iter().find(|p| p.is_default).map(|p| provider_rows::choice(&self.records, p));
        let pinned = preferred.and_then(|name| providers.iter().find(|p| p.name == *name));
        let label = preferred.map_or_else(
            || "Use hub default".into(),
            |name| pinned.map_or_else(|| name.to_string(), |p| provider_rows::choice(&self.records, p)),
        );
        let note = match (preferred, pinned, default) {
            (Some(_), Some(p), _) => format!("New workspaces start on {}.", provider_rows::choice(&self.records, p)),
            (None, _, Some(name)) => format!("New workspaces start on {name}, the hub default."),
            _ => "The selected provider is unavailable. Choose another to start new workspaces.".into(),
        };
        let host = self.clone();
        let view = state.clone();
        let menu = provider_rows::select("project-default", label)
            .off(self.hub.is_none() || state.read(cx).saving || !providers.iter().any(|p| p.settings.is_some()))
            .menu(Anchor::TopRight, move |menu, _, _| {
                let providers = host.available();
                let selected = host.project.preferred_provider();
                let default = providers.iter().find(|p| p.is_default);
                let mut follow = look::menu_row("Use hub default").chosen(selected.is_none()).off(default.is_none());
                if let Some(p) = default {
                    follow = follow.note(provider_rows::choice(&host.records, p), look::NoteKind::Detail);
                }
                let (h, v) = (host.clone(), view.clone());
                let mut menu = menu.row(follow.on_choose(move |_, cx| h.prefer(None, &v, cx))).separator();
                for provider in providers {
                    let (h, v, name) = (host.clone(), view.clone(), provider.name.clone());
                    let mut row = look::menu_row(provider.label().to_owned());
                    if let Some(details) = provider_rows::details(&host.records, provider, false) {
                        row = row.note(details, look::NoteKind::Detail);
                    }
                    menu = menu
                        .row(row.chosen(selected == Some(&name)).on_choose(move |_, cx| h.prefer(Some(&name), &v, cx)));
                }
                menu
            });
        provider_rows::setting("Default provider", note, menu, window, cx)
    }

    fn prefer(&self, choice: Option<&ProviderName>, state: &Entity<Selection>, cx: &mut App) {
        let Some(hub) = &self.hub else { return };
        if choice == self.project.preferred_provider() || state.read(cx).saving {
            return;
        }
        let Some(provider) = choice.or_else(|| self.records.providers().iter().find(|p| p.is_default).map(|p| &p.name))
        else {
            return;
        };
        let reply = hub.ask(ChangeMachine {
            project: self.project.id.clone(),
            expected: self.project.rev,
            provider: provider.clone(),
            change: MachineChange::Prefer { enabled: choice.is_some() },
        });
        state.update(cx, |state, cx| {
            state.saving = true;
            state.error = None;
            cx.notify();
            cx.spawn(async move |this, cx| {
                let result = reply.recv().await;
                let _ = this.update(cx, |state, cx| {
                    state.saving = false;
                    state.error = result.err().map(|error| error.to_string());
                    cx.notify();
                });
            })
            .detach();
        });
    }
}
