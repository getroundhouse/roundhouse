use client_core::add_project::{Listed, PickedRepository};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::{AnyElement, App, Context, Entity, IntoElement, ParentElement as _, Styled as _, Window, div, px};
use look::{ButtonKind, ControlSize, DialogWidth, RowSize, Shaped as _, Space, Type, Typeset as _};
use protocol::client::github_repositories::RepositoryVisibility;
use protocol::client::records::RepositoryChoice;

use super::Adding;
use super::creation::{Editor, Page};

pub(super) fn dialog(adding: &Entity<Adding>, cx: &App) -> look::Dialog {
    let view = adding.read(cx);
    let (title, back, confirm) = match &view.page {
        Page::New(editor) if editor.folder.is_some() => ("Create on GitHub", "Back", Some("Done")),
        Page::New(editor) if editor.edit.is_some() => ("New repository", "Cancel", Some("Save")),
        Page::New(_) => ("New repository", "Back", Some("Add repository")),
        Page::Link(_) => ("Link to GitHub", "Back", None),
        Page::Existing(_) => ("Choose a repository", "Back", None),
        Page::Main => unreachable!(),
    };
    let returning = adding.downgrade();
    let mut dialog = look::dialog(title).width(DialogWidth::Regular).child(adding.clone()).answer(
        look::button("repository-back", ButtonKind::Edged, ControlSize::Large, back).on_click(move |_, window, cx| {
            let _ = returning.update(cx, |this, cx| this.back(window, cx));
        }),
    );
    if let Some(confirm) = confirm {
        dialog = dialog.confirms(
            look::button("repository-confirm", ButtonKind::Main, ControlSize::Large, confirm)
                .off(view.draft(cx).is_none()),
        );
    }
    let confirming = adding.downgrade();
    dialog.on_confirm(move |window, cx| {
        let _ = confirming.update(cx, |this, cx| {
            if this.page.choosing() {
                if let Some(seen) =
                    this.state.listed().repositories().iter().find(|r| Some(&r.id) == this.state.chosen())
                {
                    let row = PickedRepository {
                        choice: RepositoryChoice::Github { id: seen.id.clone() },
                        name: seen.repository.to_string(),
                    };
                    this.choose(row, window, cx);
                }
            } else {
                this.finish_new(window, cx);
            }
        });
        false
    })
}

impl Adding {
    pub(super) fn editor(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = look::colors(cx);
        let detail = || div().typeset(Type::Detail, window).text_color(colors.text_muted);
        let body = v_flex().w_full().gap(Space::Medium);
        if let Page::Link(folder) = &self.page {
            return self.link_choices(folder, window, cx);
        }
        let Page::New(editor) = &self.page else { unreachable!() };
        let name =
            look::field("add-project-new-name", &self.repository_name, look::FieldKind::Boxed, ControlSize::Large);
        let left = || div().flex_none().w(px(190.0));
        let slash = || div().flex_none().typeset(Type::Body, window).text_color(colors.text_faint).child("/");
        let mut body = body;
        if self.owners.is_none() && !editor.failed {
            return body.child(name).child(detail().child("Reading GitHub accounts…")).into_any_element();
        }
        if self.owners.as_ref().is_some_and(|owners| !owners.is_empty()) {
            let owner = self.owner(editor, window, cx);
            body = body.child(
                h_flex()
                    .w_full()
                    .gap(Space::Small)
                    .items_center()
                    .child(left().child(owner))
                    .children(editor.owner.is_some().then(slash))
                    .child(div().flex_1().min_w_0().child(name)),
            );
            if let Some(owner) = &editor.owner {
                let visibility = visibility(editor.visibility, owner.internal, window, cx);
                body = body.child(
                    h_flex()
                        .w_full()
                        .gap(Space::Small)
                        .items_center()
                        .child(left().typeset(Type::Body, window).text_color(colors.text_muted).child("Visibility"))
                        .child(slash().invisible())
                        .child(div().flex_1().min_w_0().child(visibility)),
                );
            }
        } else {
            body = body.child(name);
            if editor.failed || editor.folder.is_some() {
                body = body.child(
                    detail().child("No GitHub account is available to create a repository. Go back and try again."),
                );
                if editor.folder.is_some() {
                    return body.into_any_element();
                }
            }
        }
        if let Some(message) = self.name_problem(editor, cx) {
            return body.child(detail().text_color(colors.error).child(message)).into_any_element();
        }
        body.child(self.destination(editor, window, cx)).into_any_element()
    }

    fn link_choices(&self, folder: &super::creation::Folder, window: &Window, cx: &Context<Self>) -> AnyElement {
        let colors = look::colors(cx);
        let detail = || div().typeset(Type::Detail, window).text_color(colors.text_muted);
        let body = v_flex().w_full().gap(Space::Medium);
        if matches!(self.state.listed(), Listed::NoAccount) {
            return self.no_account();
        }
        let path = folder.path.clone();
        let creating = folder.clone();
        let choosing = folder.clone();
        let rows = v_flex()
            .w_full()
            .p(look::ROWS_INSET)
            .corners(look::Corner::Card)
            .border(look::EDGE)
            .border_color(colors.control_edge)
            .bg(colors.inset)
            .child(
                look::list_row("link-create", RowSize::Regular)
                    .child(Icon::new(Lucide::FolderPlus))
                    .child("Create a new repository…")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.new_repository(Some(creating.clone()), None, window, cx);
                    })),
            )
            .child(
                look::list_row("link-existing", RowSize::Regular)
                    .child(Icon::new(Lucide::Github))
                    .child("Choose an existing repository…")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.state.clear_focus();
                        this.page = Page::Existing(choosing.clone());
                        this.search.update(cx, |field, cx| field.focus(window, cx));
                        cx.notify();
                    })),
            );
        body.child(detail().child(format!("Choose a GitHub repository for {path}."))).child(rows).into_any_element()
    }

    fn destination(&self, editor: &Editor, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let local = editor.owner.is_none();
        let managed = self.clones.as_ref().is_none_or(|s| s.managed);
        let value = self.repository_name.read(cx).value();
        let name = value.trim();
        let when = if self.project.is_some() { "save" } else { "add the project" };
        let note = if let Some(folder) = &editor.folder {
            format!(
                "When you {when}, Roundhouse will link {} to a new, empty GitHub repository. No files will be uploaded.",
                folder.path
            )
        } else if !local && managed {
            "Its clone is managed by Roundhouse.".to_owned()
        } else if let Some(parent) = &editor.parent {
            let what = if local { "The repository" } else { "Its clone" };
            let suffix = if name.is_empty() { String::new() } else { format!("/{name}") };
            let words = format!("{what} is made in {parent}{suffix} when you {when}.");
            if local && self.records.has_provider_with_separate_filesystem() {
                format!("{words} Only workspaces that run directly on {} can use it.", crate::names::HERE)
            } else {
                words
            }
        } else {
            "Choose a parent folder for the repository.".to_owned()
        };
        let gear = (local && managed).then(|| {
            look::icon_button("add-project-new-in", ButtonKind::Borderless, ControlSize::Small, IconName::Settings)
                .tooltip("Choose a parent folder")
                .on_click(cx.listener(|this, _, window, cx| this.pick_folder(true, window, cx)))
        });
        h_flex()
            .w_full()
            .gap(Space::Small)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .typeset(Type::Detail, window)
                    .text_color(look::colors(cx).text_muted)
                    .child(note),
            )
            .children(gear)
            .into_any_element()
    }

    fn owner(&self, editor: &Editor, window: &Window, cx: &Context<Self>) -> AnyElement {
        let owners = self.owners.clone().unwrap_or_default();
        let current = editor.owner.clone();
        let can_local = editor.folder.is_none();
        let (icon, title) = current
            .as_ref()
            .map_or_else(|| (Lucide::Laptop, "Not on GitHub".to_owned()), |o| (Lucide::Github, o.login.to_string()));
        let this = cx.weak_entity();
        look::select(
            "add-project-new-owner",
            icon,
            title,
            move |menu, _, _| {
                let choose = |owner: Option<protocol::client::github_repositories::RepositoryOwner>| {
                    let this = this.clone();
                    move |_: &mut Window, cx: &mut App| {
                        let _ = this.update(cx, |this, cx| {
                            if let Page::New(editor) = &mut this.page {
                                if editor.owner != owner {
                                    editor.visibility = RepositoryVisibility::Private;
                                }
                                editor.owner.clone_from(&owner);
                                cx.notify();
                            }
                        });
                    }
                };
                let mut menu = menu;
                for owner in &owners {
                    menu = menu.row(
                        look::menu_row(owner.login.to_string())
                            .icon(Lucide::Github)
                            .chosen(current.as_ref() == Some(owner))
                            .on_choose(choose(Some(owner.clone()))),
                    );
                }
                if can_local {
                    menu = menu.separator().row(
                        look::menu_row("Not on GitHub")
                            .icon(Lucide::Laptop)
                            .chosen(current.is_none())
                            .on_choose(choose(None)),
                    );
                }
                menu
            },
            window,
            cx,
        )
    }
}

fn visibility(current: RepositoryVisibility, internal: bool, window: &Window, cx: &Context<Adding>) -> AnyElement {
    use RepositoryVisibility::{Internal, Private, Public};
    let label = |seen| match seen {
        Public => (Lucide::Globe, "Public"),
        Internal => (Lucide::Building2, "Internal"),
        Private => (Lucide::Lock, "Private"),
    };
    let (icon, title) = label(current);
    let this = cx.weak_entity();
    look::select(
        "add-project-new-visibility",
        icon,
        title,
        move |menu, _, _| {
            let mut menu = menu;
            for seen in [Public, Internal, Private] {
                if seen == Internal && !internal {
                    continue;
                }
                let (icon, title) = label(seen);
                let this = this.clone();
                menu = menu.row(look::menu_row(title).icon(icon).chosen(seen == current).on_choose(move |_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if let Page::New(editor) = &mut this.page {
                            editor.visibility = seen;
                            cx.notify();
                        }
                    });
                }));
            }
            menu
        },
        window,
        cx,
    )
}
