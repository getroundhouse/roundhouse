use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{Anchor, App, Div, ParentElement as _, Pixels, Styled as _, Window};
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, RowSize, Space};
use protocol::client::providers::Configurations;
use protocol::model::{ConfiguredProvider, Project};

use super::super::{layout, provider_rows};
use super::navigation::{self, click};
use super::{Handle, ProviderAction, ProviderPage};

pub struct Machines<'a> {
    pub project: &'a Project,
    pub providers: &'a Configurations,
    pub hub: &'a str,
    pub disabled: bool,
    pub handle: Handle<ProviderAction>,
}

impl Machines<'_> {
    pub fn draw(
        &self,
        width: Pixels,
        window: &Window,
        cx: &App,
        summary: impl Fn(&ConfiguredProvider) -> Option<(String, &'static str)>,
    ) -> Div {
        let available = navigation::ordered(&self.providers.items)
            .into_iter()
            .filter(|p| p.available_to(&self.project.id))
            .collect::<Vec<_>>();
        let manage =
            look::button("manage-providers", ButtonKind::Quiet, ControlSize::Regular, "Manage providers on hub")
                .icon(IconName::Server)
                .on_click(click(&self.handle, ProviderAction::Open(ProviderPage::List)));
        let header = v_flex()
            .gap(Space::Small)
            .child(layout::header("Machines", manage, window))
            .child(self.default_row(&available, window, cx));
        let local = available.iter().find(|p| p.name.is_local());
        let mut page =
            layout::page(layout::FORM).gap(if local.is_some() { Space::Medium } else { Space::XLarge }).child(header);
        if available.is_empty() {
            return page.child(look::nothing_to_show("No providers available"));
        }
        if let Some(p) = local {
            let edit = look::button("configure-local", ButtonKind::Quiet, ControlSize::Regular, "Configure on hub")
                .icon(IconName::Server)
                .on_click(click(&self.handle, ProviderAction::Open(ProviderPage::General(p.name.clone()))));
            let caption = navigation::caption(p.label(), format!("Runs directly on {}", self.hub), window, cx);
            let row = h_flex()
                .px(Space::Medium)
                .py(Space::Medium)
                .gap(Space::Medium)
                .child(
                    Icon::new(IconName::HardDrive)
                        .sized(IconSize::Large, window)
                        .text_color(look::colors(cx).text_muted),
                )
                .child(caption)
                .child(edit);
            page = page.child(row);
        }
        let rows = available
            .into_iter()
            .filter(|p| !p.name.is_local())
            .filter_map(|p| {
                let (size, image) = summary(p)?;
                let (name, details) = provider_rows::identity(self.providers, p, false);
                let machine =
                    client_ui::collections::Machine { name, details: details.unwrap_or_default(), size, image };
                let open = click(&self.handle, ProviderAction::Configure(p.name.clone()));
                let row = look::list_row(format!("provider-{}", p.name), RowSize::Large).on_click(open);
                Some((machine, row))
            })
            .collect::<Vec<_>>();
        if !rows.is_empty() {
            page = page.child(client_ui::collections::machine_table(rows, width.min(layout::FORM), window, cx));
        }
        page
    }

    fn default_row(&self, providers: &[&ConfiguredProvider], window: &Window, cx: &App) -> Div {
        let preferred = self.project.preferred_provider();
        let default = providers.iter().find(|p| p.is_default).map(|p| provider_rows::choice(self.providers, p));
        let pinned = preferred.and_then(|name| providers.iter().find(|p| p.name == *name));
        let label = preferred.map_or_else(
            || "Use hub default".into(),
            |name| pinned.map_or_else(|| name.to_string(), |p| provider_rows::choice(self.providers, p)),
        );
        let note = match (preferred, pinned, &default) {
            (Some(_), Some(p), _) => format!("New workspaces start on {}.", provider_rows::choice(self.providers, p)),
            (None, _, Some(name)) => format!("New workspaces start on {name}, the hub default."),
            _ => "The selected provider is unavailable. Choose another to start new workspaces.".into(),
        };
        let action = self.handle.clone();
        let selected = preferred.cloned();
        let choices = super::choices::Choices::new(self.providers, providers.iter().copied(), preferred);
        let menu = provider_rows::select("project-default", label).off(self.disabled || providers.is_empty()).menu(
            Anchor::TopRight,
            move |menu, _, _| {
                let mut follow = look::menu_row("Use hub default").chosen(selected.is_none()).off(default.is_none());
                if let Some(name) = &default {
                    follow = follow.note(name.clone(), look::NoteKind::Detail);
                }
                let reset = action.clone();
                let follows = selected.is_none();
                let menu = menu
                    .row(follow.on_choose(move |window, cx| {
                        if !follows {
                            reset(ProviderAction::ProjectDefault(None), window, cx);
                        }
                    }))
                    .separator();
                let action = action.clone();
                choices.append(menu, move |name, window, cx| {
                    action(ProviderAction::ProjectDefault(Some(name)), window, cx);
                })
            },
        );
        provider_rows::setting("Default provider", note, menu, window, cx)
    }
}
