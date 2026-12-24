use gpui_kit::component::v_flex;
use gpui_kit::{Anchor, App, Div, ParentElement as _, Styled as _, Window, div};
use look::{ButtonKind, ControlSize};
use protocol::client::machines::ProviderChange;
use protocol::model::{ConfiguredProvider, ProjectId};

use super::management::Editor;
use super::provider_rows;

impl Editor {
    pub(super) fn general(&self, p: &ConfiguredProvider, window: &mut Window, cx: &mut App) -> Div {
        let rows = v_flex().child(self.name_row(p, window, cx)).child(self.access_row(p, window, cx));
        if p.name.is_local() {
            let storage = self.asking.as_ref().and_then(|asking| {
                super::storage::row(
                    asking.hub.client(),
                    self.within.provider.entity_id(),
                    &self.within.hub_name,
                    self.within.here,
                    self.feedback(cx).busy(),
                    window,
                    cx,
                )
            });
            return rows.children(storage);
        }
        rows.child(self.remove_row(p, window, cx))
    }

    fn name_row(&self, p: &ConfiguredProvider, window: &mut Window, cx: &mut App) -> Div {
        if p.settings.is_none() {
            return provider_rows::setting(
                "Name",
                "This hub’s provider configuration is read-only.",
                div().child(p.label().to_owned()),
                window,
                cx,
            );
        }
        let key = format!("provider-name-{}-{}-{}", self.within.provider.entity_id(), p.name, p.label());
        let editor = self.clone();
        let provider = p.clone();
        let controls = super::super::rename::field(
            key,
            "provider-name",
            p.label(),
            self.disabled(cx),
            window,
            cx,
            move |name, cx| {
                let mut settings = provider.settings.clone().unwrap_or_default();
                settings.label = Some(name);
                editor.save(&provider, settings, cx);
            },
        );
        provider_rows::setting("Name", "", controls, window, cx)
    }

    fn access_row(&self, p: &ConfiguredProvider, window: &Window, cx: &App) -> Div {
        if p.is_default {
            return provider_rows::setting(
                "Available to",
                "The hub default must be available to every project.",
                div().text_color(look::colors(cx).text_muted).child("All projects"),
                window,
                cx,
            );
        }
        let settings = p.settings.clone().unwrap_or_default();
        let label = self.access_label(settings.project.as_ref());
        let (editor, provider) = (self.clone(), p.clone());
        let menu = provider_rows::select("provider-access", label).off(self.disabled(cx) || p.settings.is_none()).menu(
            Anchor::TopRight,
            move |menu, _, _| {
                let editor = editor.clone();
                let p = provider.clone();
                let profile = settings.clone();
                let current = profile.project.clone();
                let choices = editor.clone();
                choices.access_menu(menu, current.as_ref(), move |project, cx| {
                    let mut profile = profile.clone();
                    if profile.project != project {
                        profile.project = project;
                        editor.save(&p, profile, cx);
                    }
                })
            },
        );
        let note = if p.settings.as_ref().is_some_and(|s| s.project.is_some()) {
            "Only this project can start workspaces here."
        } else {
            "Includes projects added to this hub later."
        };
        provider_rows::setting("Available to", note, menu, window, cx)
    }

    fn remove_row(&self, p: &ConfiguredProvider, window: &Window, cx: &App) -> Div {
        let editor = self.clone();
        let provider = p.clone();
        let remove = look::button("remove-provider", ButtonKind::Removes, ControlSize::Regular, "Remove provider")
            .off(p.is_default || self.disabled(cx) || p.settings.is_none())
            .on_click(move |_, window, cx| {
                let editor = editor.clone();
                let p = provider.clone();
                let name = provider_rows::choice(&editor.providers, &p);
                look::open_dialog(window, cx, move |_, _| {
                    let (editor, p) = (editor.clone(), p.clone());
                    look::dialog(format!("Remove {name}?"))
                        .lead("This deletes the scripts and size settings saved for this connection across all projects. Projects that use it as their default will use the hub default.")
                        .closes(look::button("keep-provider", ButtonKind::Quiet, ControlSize::Large, "Cancel"))
                        .confirms(look::button(
                            "confirm-remove-provider",
                            ButtonKind::Removes,
                            ControlSize::Large,
                            "Remove provider",
                        ))
                        .on_confirm(move |_, cx| {
                            editor.change(&p, ProviderChange::Remove, cx);
                            true
                        })
                });
            });
        let note = if p.is_default {
            "Choose another hub default before removing this provider."
        } else {
            "Disconnect this provider from the hub."
        };
        provider_rows::setting("Remove provider", note, remove, window, cx)
    }

    pub(super) fn access_label(&self, project: Option<&ProjectId>) -> String {
        match project {
            None => "All projects".into(),
            Some(id) => self.records.project(id).map_or_else(|| "Missing project".into(), |p| p.name.clone()),
        }
    }

    pub(super) fn access_menu(
        &self,
        menu: look::Menu,
        current: Option<&ProjectId>,
        pick: impl Fn(Option<ProjectId>, &mut App) + Clone + 'static,
    ) -> look::Menu {
        let all = pick.clone();
        let mut menu =
            menu.row(look::menu_row("All projects").chosen(current.is_none()).on_choose(move |_, cx| all(None, cx)));
        if !self.records.projects().is_empty() {
            menu = menu.separator().label("One project");
        }
        for project in self.records.projects() {
            let (id, pick) = (project.id.clone(), pick.clone());
            menu = menu.row(
                look::menu_row(project.name.clone())
                    .chosen(current == Some(&id))
                    .on_choose(move |_, cx| pick(Some(id.clone()), cx)),
            );
        }
        menu
    }
}
