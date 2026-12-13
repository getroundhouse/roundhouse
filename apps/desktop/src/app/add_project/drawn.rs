use std::ops::Range;

use client_core::add_project::{Listed, PickedRepository, Toward};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{MoveDown, MoveUp};
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Styled as _, TestSupportExt as _, Window, div, uniform_list,
};
use look::{ButtonKind, ControlSize, DialogWidth, RowSize, Shaped as _, Space, Type, Typeset as _};
use protocol::client::records::RepositoryChoice;

use super::dialog::Adding;
use super::rows::{self, Row, Selection};

pub(super) fn dialog(adding: &Entity<Adding>, cx: &App) -> look::Dialog {
    let view = adding.read(cx);
    let (title, action) =
        if view.project.is_some() { ("Repositories", "Save") } else { ("Add project", "Add project") };
    let state = &view.state;
    let action = if state.failure().is_some() && state.can_add() { "Try again" } else { action };
    let confirming = adding.clone();
    let closing = adding.downgrade();
    look::dialog(title)
        .width(DialogWidth::Regular)
        .child(adding.clone())
        .closes(look::button("cancel-add-project", ButtonKind::Edged, ControlSize::Large, "Cancel"))
        .confirms(
            look::button("add-project-confirm", ButtonKind::Main, ControlSize::Large, action)
                .off(!state.can_add() && !state.adding() && state.chosen().is_none())
                .waiting(state.adding()),
        )
        .on_close(move |_, cx| {
            let _ = closing.update(cx, |this, _| this.cancel());
        })
        .on_confirm(move |window, cx| {
            confirming.update(cx, |this, cx| this.add(window, cx));
            false
        })
}

impl Render for Adding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let edge = look::colors(cx).edge;
        let rule = || div().w_full().h(look::EDGE).bg(edge);
        let search = div()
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
            );
        let folder = self.clones.is_some().then(|| {
            v_flex().child(rule()).child(
                div().p(look::ROWS_INSET).child(
                    look::list_row("add-project-folder", RowSize::Regular)
                        .off(self.state.adding())
                        .child(gpui_kit::component::Icon::new(Lucide::FolderOpen))
                        .child("From a folder…")
                        .on_click(cx.listener(|this, _, window, cx| this.pick_folder(false, window, cx))),
                ),
            )
        });
        let list = self.list(cx);
        v_flex()
            .id("add-project-dialog")
            .w_full()
            .gap(Space::Medium)
            .children(self.project.is_none().then(|| {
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
                    .child(search)
                    .child(rule())
                    .child(div().h(RowSize::Regular.height(window) * 8.5).child(list))
                    .children(folder),
            )
            .child(self.note(window, cx))
            .test_support()
    }
}

impl Adding {
    fn note(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(why) = self.state.failure() {
            div()
                .id("add-project-failure")
                .typeset(Type::Detail, window)
                .text_color(look::colors(cx).error)
                .child(why.to_owned())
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
        let mut folders = self.state.selected().iter().filter(|r| matches!(r.choice, RepositoryChoice::Folder { .. }));
        let prefix = match (folders.next(), folders.next()) {
            (Some(one), None) => format!("{} stays where it is. ", one.name),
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

    fn existing(&self) -> Vec<Row> {
        let separate = self.records.has_provider_with_separate_filesystem();
        self.project
            .iter()
            .flat_map(|id| self.records.repositories(id))
            .map(|repo| Row {
                id: format!("in-project-{}", repo.id),
                name: self.records.github_name(&repo.link).map_or_else(|| repo.name.clone(), ToString::to_string),
                place: repo.origin.checkout().unwrap_or("Managed by Roundhouse").to_owned(),
                linked: repo.link.github().is_some(),
                selection: Selection::Existing,
                focused: false,
                warning: separate && repo.origin.url().is_none(),
            })
            .collect()
    }

    fn choices(&self) -> Vec<PickedRepository> {
        let selected = self.state.selected();
        let others = self.state.listed().repositories().iter().filter_map(|seen| {
            let choice = RepositoryChoice::Github { id: seen.id.clone() };
            let in_project = self
                .project
                .as_ref()
                .is_some_and(|id| self.records.repositories(id).any(|r| r.link.github() == Some(&seen.id)));
            if in_project || selected.iter().any(|r| r.choice == choice) {
                return None;
            }
            Some(PickedRepository { choice, name: seen.repository.to_string() })
        });
        selected.iter().cloned().chain(others).collect()
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let choices = self.choices();
        let existing = self.existing();
        let count = choices.len() + existing.len();
        if count == 0 {
            match self.state.listed() {
                Listed::NoAccount => return self.no_account(),
                Listed::Reading => {
                    return look::nothing_to_show("Loading your repositories from GitHub…")
                        .id("add-project-reading")
                        .into_any_element();
                }
                Listed::Failed(why) => return unlisted(why, cx),
                Listed::Read { .. } if !self.state.listed().has_more() => {
                    return look::nothing_to_show(nothing_matches(self.state.search()))
                        .id("add-project-none")
                        .into_any_element();
                }
                Listed::Read { .. } => {}
            }
        }
        let count = count + usize::from(self.state.listed().has_more());
        let rows = uniform_list(
            "add-project-rows",
            count,
            cx.processor(move |this, range, window, cx| this.rows(range, &existing, &choices, window, cx)),
        );
        div()
            .id("add-project-list")
            .size_full()
            .child(rows.track_scroll(&self.scroll).size_full().p(look::ROWS_INSET))
            .test_support()
            .into_any_element()
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        existing: &[Row],
        choices: &[PickedRepository],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if range.end > existing.len() + choices.len() {
            self.more(cx);
        }
        range
            .map(|index| {
                if let Some(row) = existing.get(index) {
                    let picture = self.picture(row, cx);
                    return row.clone().draw(None, picture, None, window, cx).into_any_element();
                }
                let index = index - existing.len();
                let Some(pick) = choices.get(index).cloned() else { return rows::reading_more(window, cx) };
                let checked = index < self.state.selected().len();
                let mut warning = false;
                let mut name = pick.name.clone();
                let (id, place, linked, focused) = match &pick.choice {
                    RepositoryChoice::Folder { path } => {
                        let folder = self.folders.get(path);
                        warning = self.records.has_provider_with_separate_filesystem()
                            && folder.is_some_and(|f| !f.has_address);
                        let github = folder.and_then(|f| f.github.as_ref());
                        if let Some(repository) = github {
                            name = repository.to_string();
                        }
                        let place = folder.map_or_else(|| path.clone(), |f| f.path.clone());
                        (format!("project-folder-{index}"), place, github.is_some(), false)
                    }
                    RepositoryChoice::Github { id } => {
                        let parent = self.clones.as_ref().filter(|s| !s.managed).and_then(|s| s.folder.as_ref());
                        let place = parent.map_or_else(
                            || "Managed by Roundhouse".to_owned(),
                            |path| format!("{path}/{}", pick.name.rsplit('/').next().unwrap_or_default()),
                        );
                        (format!("github-repository-{id}"), place, true, self.state.chosen() == Some(id))
                    }
                };
                let selection = if checked { Selection::Checked } else { Selection::Unchecked };
                let row = Row { id, name, place, linked, selection, focused, warning };
                self.choice_row(row, pick, index, window, cx)
            })
            .collect()
    }

    fn choice_row(
        &mut self,
        row: Row,
        pick: PickedRepository,
        index: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let picture = self.picture(&row, cx);
        let step = self.state.step_at(index);
        if let RepositoryChoice::Folder { path } = &pick.choice {
            let path = path.clone();
            let remove = (!self.state.adding() && self.hovered_folder.as_ref() == Some(&path)).then(|| {
                look::icon_button(
                    format!("remove-folder-{index}"),
                    ButtonKind::Borderless,
                    ControlSize::Small,
                    IconName::Close,
                )
                .tooltip("Remove from this selection")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.hovered_folder = None;
                    this.toggle(pick.clone(), window, cx);
                }))
                .into_any_element()
            });
            return row
                .draw(step, picture, remove, window, cx)
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    if *over {
                        this.hovered_folder = Some(path.clone());
                    } else if this.hovered_folder.as_ref() == Some(&path) {
                        this.hovered_folder = None;
                    }
                    cx.notify();
                }))
                .into_any_element();
        }
        row.draw(step, picture, None, window, cx)
            .off(self.state.adding())
            .on_click(cx.listener(move |this, _, window, cx| this.toggle(pick.clone(), window, cx)))
            .into_any_element()
    }

    fn no_account(&self) -> AnyElement {
        let connect = self.connect.clone();
        look::empty(look::EmptyKind::Missing, "No GitHub account")
            .id("add-project-no-account")
            .says("Connect a GitHub account to pick from the repositories it can see.")
            .answer(
                look::button("add-project-connect", ButtonKind::Edged, ControlSize::Large, "Open Settings").on_click(
                    move |_, window, cx| {
                        look::close_dialog(window, cx);
                        connect(window, cx);
                    },
                ),
            )
            .into_any_element()
    }
}

fn unlisted(why: &str, cx: &mut Context<Adding>) -> AnyElement {
    look::empty(look::EmptyKind::Failed, "Couldn't read GitHub")
        .id("add-project-unlisted")
        .says(why.to_owned())
        .answer(
            look::button("add-project-try-again", ButtonKind::Edged, ControlSize::Large, "Try Again")
                .on_click(cx.listener(|this, _, _, cx| this.try_again(cx))),
        )
        .into_any_element()
}

fn nothing_matches(search: &str) -> String {
    match search.trim() {
        "" => "Your GitHub accounts can't see any repository.".to_owned(),
        search => format!("No repository your GitHub accounts can see matches “{search}”."),
    }
}
