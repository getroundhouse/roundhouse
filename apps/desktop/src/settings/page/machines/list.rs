use gpui_kit::component::v_flex;
use gpui_kit::{App, Div, Entity, ParentElement as _, Window};
use protocol::client::machines::{ChangeMachine, MachineChange};
use protocol::client::providers::Configurations;
use protocol::model::{ConfiguredProvider, ImageState, ProviderName};

use super::super::Within;
use super::super::screens::{Machines, ProviderAction};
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
        providers: &Configurations,
        selection: &Entity<Option<ProviderName>>,
        within: &Within,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let state = window.use_keyed_state(format!("preferred-{}", self.project.id), cx, |_, _| Selection::default());
        let host = self.clone();
        let view = state.clone();
        let target = selection.clone();
        let default = providers.items.iter().find(|p| p.is_default).map(|p| p.name.clone());
        let parent = within.clone();
        let page = Machines {
            providers,
            project: &self.project,
            hub: &within.hub_name,
            disabled: self.hub.is_none() || state.read(cx).saving,
            handle: std::rc::Rc::new(move |action, window, cx| match action {
                ProviderAction::Configure(name) => target.update(cx, |chosen, cx| {
                    *chosen = Some(name);
                    cx.notify();
                }),
                ProviderAction::ProjectDefault(name) => host.prefer(name.as_ref(), default.as_ref(), &view, cx),
                ProviderAction::Open(page) => parent.open_provider(page, window, cx),
                ProviderAction::Add
                | ProviderAction::Test(_)
                | ProviderAction::MakeDefault(_)
                | ProviderAction::ChooseCli(_, _) => {}
            }),
        };
        v_flex()
            .children(state.read(cx).error.clone().map(|error| look::banner(look::BannerKind::Error).child(error)))
            .child(page.draw(within.width, window, cx, |provider| self.summary(providers, provider)))
    }

    fn summary(&self, providers: &Configurations, provider: &ConfiguredProvider) -> Option<(String, &'static str)> {
        let name = &provider.name;
        let display = providers.display.get(name)?;
        let images = display.base_images;
        if !images && !display.sizes {
            return None;
        }
        let saved = self.project.machines.get(name);
        let size = saved
            .and_then(|m| m.size)
            .or_else(|| provider.settings.as_ref()?.size(saved.and_then(|m| m.preset.as_deref())));
        let image = if images {
            self.project
                .images
                .iter()
                .find(|build| {
                    build.provider == *name && !matches!(build.state, ImageState::Removed | ImageState::Available)
                })
                .map_or("Not built", |build| {
                    if build.state == ImageState::Current { "Ready" } else { builds::state(build.state) }
                })
        } else if provider.status == protocol::model::ProviderStatus::Connected {
            "No image"
        } else {
            "Unknown"
        };
        Some((sizing::label(size), image))
    }

    fn prefer(
        &self,
        choice: Option<&ProviderName>,
        default: Option<&ProviderName>,
        state: &Entity<Selection>,
        cx: &mut App,
    ) {
        let Some(hub) = &self.hub else { return };
        if choice == self.project.preferred_provider() || state.read(cx).saving {
            return;
        }
        let Some(provider) = choice.or(default) else { return };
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
