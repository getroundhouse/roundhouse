use client_core::add_project::Toward;
use client_ui::use_subscription;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{MoveDown, MoveUp};
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{ButtonKind, ControlSize, DialogWidth, RowSize, Shaped as _, Space, Type, Typeset as _};
use protocol::client::providers::ProvidersClient;

use super::creation::Page;
use super::dialog::Adding;

pub(super) fn dialog(adding: &Entity<Adding>, cx: &App) -> look::Dialog {
    let view = adding.read(cx);
    if !matches!(view.page, Page::Main) {
        return super::editor::dialog(adding, cx);
    }
    let (title, action) =
        if view.project.is_some() { ("Repositories", "Save") } else { ("Add project", "Add project") };
    let state = &view.state;
    let action = if state.failure().is_some() && state.can_add() { "Try again" } else { action };
    let confirming = adding.clone();
    let closing = adding.downgrade();
    let dialog = look::dialog(title)
        .width(DialogWidth::Regular)
        .child(adding.clone())
        .closes(look::button("cancel-add-project", ButtonKind::Edged, ControlSize::Large, "Cancel"))
        .confirms(
            look::button("add-project-confirm", ButtonKind::Main, ControlSize::Large, action)
                .off(
                    view.checking(cx)
                        || view.none_left()
                        || view.remove.is_empty() && !state.can_add() && !state.adding() && state.chosen().is_none(),
                )
                .waiting(state.adding()),
        )
        .on_close(move |_, cx| {
            let _ = closing.update(cx, |this, _| this.cancel());
        })
        .on_confirm(move |window, cx| {
            confirming.update(cx, |this, cx| this.add(window, cx));
            false
        });
    if view.none_left() {
        dialog.start(div().text_color(look::colors(cx).text_muted).child("Choose at least one repository."))
    } else {
        dialog
    }
}

impl Render for Adding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh_queries(cx);
        let key = format!("provider-list-{}", cx.entity_id());
        let api: ProvidersClient = self.hub.client();
        let separate = use_subscription(key, api.configurations(), window, cx)
            .configurations(&self.records)
            .is_ok_and(|list| list.is_some_and(|list| list.value.has_separate_filesystem()));
        if matches!(self.page, Page::New(_) | Page::Link(_)) {
            return self.editor(separate, window, cx);
        }
        let choosing = self.page.choosing();
        let edge = look::colors(cx).edge;
        let rule = || div().w_full().h(look::EDGE).bg(edge);
        let folder = (!choosing && self.clones.is_some()).then(|| {
            v_flex().child(rule()).child(
                v_flex()
                    .p(look::ROWS_INSET)
                    .child(
                        look::list_row("add-project-folder", RowSize::Regular)
                            .off(self.state.adding())
                            .child(gpui_kit::component::Icon::new(Lucide::FolderOpen))
                            .child("From a folder…")
                            .on_click(cx.listener(|this, _, window, cx| this.pick_folder(false, window, cx))),
                    )
                    .children(self.clones.is_some().then(|| {
                        look::list_row("add-project-new", RowSize::Regular)
                            .off(self.state.adding())
                            .child(gpui_kit::component::Icon::new(Lucide::FolderPlus))
                            .child("New repository…")
                            .on_click(cx.listener(|this, _, window, cx| this.new_repository(None, None, window, cx)))
                    })),
            )
        });
        let list = self.list(separate, cx);
        v_flex()
            .id("add-project-dialog")
            .w_full()
            .gap(Space::Medium)
            .children((!choosing && self.project.is_none()).then(|| {
                look::field("add-project-name", &self.name, look::FieldKind::Boxed, ControlSize::Large)
                    .off(self.state.adding())
            }))
            .child(
                v_flex()
                    .w_full()
                    .overflow_hidden()
                    .corners(look::Corner::Card)
                    .border(look::EDGE)
                    .border_color(look::colors(cx).control_edge)
                    .bg(look::colors(cx).inset)
                    .child(self.search_field(cx))
                    .child(rule())
                    .child(div().h(RowSize::Regular.height(window) * 8.5).child(list))
                    .children(folder),
            )
            .children((!choosing).then(|| self.note(window, cx)))
            .test_support()
            .into_any_element()
    }
}

impl Adding {
    fn refresh_queries(&self, cx: &mut App) {
        for folder in self.folders.values() {
            folder.refresh_if_needed(cx);
        }
        if let Some(owners) = &self.owners {
            owners.refresh_if_needed(cx);
        }
    }

    fn search_field(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        div()
            .w_full()
            .py(look::ROWS_INSET)
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.step(Toward::Next, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.step(Toward::Previous, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(
                look::field("add-project-search", &self.search, look::FieldKind::Bare, ControlSize::Large)
                    .icon(IconName::Search),
            )
    }

    fn note(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(why) = self.state.failure() {
            let why = SharedString::from(why.to_owned());
            div()
                .id("add-project-failure")
                .role(Role::Alert)
                .aria_label(why.clone())
                .typeset(Type::Detail, window)
                .text_color(look::colors(cx).error)
                .child(why)
                .test_support()
                .into_any_element()
        } else {
            self.location(window, cx)
        }
    }

    fn location(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let text = div().flex_1().min_w_0().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted);
        let Some(clones) = &self.clones else {
            return text.child("The hub manages its own clone of each repository.").into_any_element();
        };
        let managed = clones.managed;
        let remembered = clones.folder.clone();
        let mut folders = self.state.selected().iter().filter_map(|r| {
            let path = r.choice.folder()?;
            std::path::Path::new(path).file_name()?.to_str()
        });
        let prefix = match (folders.next(), folders.next()) {
            (Some(one), None) => format!("{one} stays where it is. "),
            (Some(_), Some(_)) => "The folders you added stay where they are. ".to_owned(),
            _ => String::new(),
        };
        let note = match &remembered {
            Some(path) if !managed => format!("{prefix}Roundhouse puts its clones in {path}."),
            _ => format!("{prefix}Roundhouse manages its clones internally."),
        };
        let this = cx.weak_entity();
        let gear =
            look::icon_button("add-project-clones", ButtonKind::Borderless, ControlSize::Small, IconName::Settings)
                .off(self.state.adding())
                .menu(Anchor::TopLeft, move |menu: look::Menu, _: &mut Window, _: &mut App| {
                    let switch = |managed| {
                        let this = this.clone();
                        move |_: &mut Window, cx: &mut App| {
                            let _ = this.update(cx, |this, cx| {
                                if let Some(clones) = &mut this.clones {
                                    clones.managed = managed;
                                }
                                cx.notify();
                            });
                        }
                    };
                    let mut menu = menu
                        .row(
                            look::menu_row("Managed by Roundhouse")
                                .icon(Lucide::HardDrive)
                                .chosen(managed)
                                .on_choose(switch(true)),
                        )
                        .separator();
                    if let Some(folder) = &remembered {
                        menu = menu.row(
                            look::menu_row(format!("In {folder}"))
                                .icon(Lucide::Folder)
                                .chosen(!managed)
                                .on_choose(switch(false)),
                        );
                    }
                    let chooser = this.clone();
                    menu.row(look::menu_row("Choose a Folder…").icon(Lucide::FolderOpen).on_choose(
                        move |window, cx| {
                            let _ = chooser.update(cx, |this, cx| this.pick_folder(true, window, cx));
                        },
                    ))
                });
        h_flex().w_full().gap(Space::Small).child(text.child(note)).child(gear).into_any_element()
    }
}
