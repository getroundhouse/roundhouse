use std::ops::Range;

use client_core::add_project::{Listed, PickedRepository};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::IconName;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    TestSupportExt as _, Window, div, uniform_list,
};
use look::{ButtonKind, ControlSize};
use protocol::client::records::{FolderState, GithubTarget, RepositoryChoice};

use super::Adding;
use super::creation::{Folder, Page};
use super::rows::{self, Row, Selection};

impl Adding {
    pub(super) fn existing(&self) -> impl Iterator<Item = &protocol::model::Repository> {
        let project = self.project.as_ref().filter(|_| !self.page.choosing());
        project.into_iter().flat_map(|id| self.records.repositories(id)).filter(|repo| {
            !self.state.selected().iter().any(
                |r| matches!(&r.choice, RepositoryChoice::SetUpFolder { repository: Some(id), .. } if id == &repo.id),
            )
        })
    }

    fn existing_rows(&self, separate: bool) -> Vec<Row> {
        self.existing()
            .map(|repo| Row {
                made: false,
                linkable: (self.clones.is_some() && repo.origin.url().is_none() && repo.origin.checkout().is_some())
                    .then(|| repo.id.clone()),
                id: format!("in-project-{}", repo.id),
                name: self.records.github_name(&repo.link).map_or_else(|| repo.name.clone(), ToString::to_string),
                place: repo.origin.checkout().unwrap_or("Managed by Roundhouse").to_owned(),
                linked: repo.link.github().is_some(),
                selection: Selection::Existing { id: repo.id.clone(), checked: !self.remove.contains(&repo.id) },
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
            if in_project || selected.iter().any(|r| r.choice.github_id() == Some(&seen.id)) {
                return None;
            }
            Some(PickedRepository { choice, name: seen.repository.to_string() })
        });
        selected.iter().filter(|_| !self.page.choosing()).cloned().chain(others).collect()
    }

    pub(super) fn list(&self, separate: bool, cx: &mut Context<Self>) -> AnyElement {
        let choices = self.choices();
        let existing = self.existing_rows(separate);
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
            cx.processor(move |this, range, window, cx| this.rows(range, &existing, &choices, separate, window, cx)),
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
        separate: bool,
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
                    let action = row.linkable.as_ref().map(|repo| {
                        self.link_button(
                            &row.id,
                            Folder {
                                path: row.place.clone(),
                                repository: Some(repo.clone()),
                                initialize: false,
                                index: None,
                            },
                            cx,
                        )
                    });
                    let Selection::Existing { id, .. } = row.selection.clone() else { return div().into_any_element() };
                    return row
                        .clone()
                        .draw(None, picture, (None, action), window, cx)
                        .off(self.state.adding())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.remove.contains(&id) {
                                this.remove.retain(|repo| *repo != id);
                            } else {
                                this.remove.push(id.clone());
                            }
                            cx.notify();
                        }))
                        .into_any_element();
                }
                let index = index - existing.len();
                let Some(pick) = choices.get(index).cloned() else { return rows::reading_more(window, cx) };
                let row = self.describe(&pick, index, separate, cx);
                self.choice_row(row, pick, index, window, cx)
            })
            .collect()
    }

    fn describe(&self, pick: &PickedRepository, index: usize, separate: bool, cx: &App) -> Row {
        let checked = !self.page.choosing() && index < self.state.selected().len();
        let mut row = Row {
            id: format!("project-folder-{index}"),
            name: pick.name.clone(),
            place: String::new(),
            linked: false,
            selection: if checked {
                Selection::Checked
            } else {
                Selection::Available { focused: false, single: self.page.choosing() }
            },

            warning: false,
            made: false,
            linkable: None,
        };
        let parent = self.clones.as_ref().and_then(|s| s.folder.as_ref());
        let managed = self.clones.as_ref().is_none_or(|s| s.managed);
        match &pick.choice {
            RepositoryChoice::Folder { path } | RepositoryChoice::SetUpFolder { path, .. } => {
                let folder = self.folder(path, cx);
                let linking = matches!(pick.choice, RepositoryChoice::SetUpFolder { github: Some(_), .. });
                row.made =
                    matches!(pick.choice, RepositoryChoice::SetUpFolder { github: Some(GithubTarget::New { .. }), .. });
                row.linked = linking;
                if let Some(repository) = folder.and_then(|f| f.github.as_ref()) {
                    row.name = repository.to_string();
                    row.linked = true;
                }
                row.warning = !linking && separate && folder.is_some_and(|f| !f.has_address);
                row.place = folder_tooltip(path, folder);
            }
            RepositoryChoice::Github { .. }
            | RepositoryChoice::NewGithub { .. }
            | RepositoryChoice::NewLocal { .. } => {
                row.linked = !matches!(pick.choice, RepositoryChoice::NewLocal { .. });
                row.place = parent.filter(|_| !managed || !row.linked).map_or_else(
                    || "Managed by Roundhouse".to_owned(),
                    |path| format!("{path}/{}", pick.name.rsplit('/').next().unwrap_or_default()),
                );
                if let RepositoryChoice::Github { id } = &pick.choice {
                    row.id = format!("github-repository-{id}");
                    if let Selection::Available { focused, .. } = &mut row.selection {
                        *focused = self.state.chosen() == Some(id);
                    }
                } else {
                    row.id = format!("project-new-{index}");
                    row.made = true;
                    row.warning = !row.linked && separate;
                }
            }
        }
        row
    }

    fn link_button(&self, id: &str, folder: Folder, cx: &mut Context<Self>) -> AnyElement {
        look::button(format!("link-{id}"), ButtonKind::Outlined, ControlSize::Small, "Link")
            .icon(Lucide::Github)
            .tooltip("Link to GitHub")
            .accessibility_label("Link to GitHub")
            .off(self.state.adding())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.page = Page::Link(folder.clone());
                cx.notify();
            }))
            .into_any_element()
    }

    fn action(&self, pick: &PickedRepository, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut linking = None;
        if let Some(path) = pick.choice.folder() {
            let checked = self.folder(path, cx);
            let can_link = self.clones.is_some() && checked.is_some_and(|f| !f.has_address);
            let mut folder = Folder {
                path: checked.map_or_else(|| path.to_owned(), |f| f.path.clone()),
                initialize: self.is_outside_git(path, cx),
                repository: None,
                index: Some(index),
            };
            if let RepositoryChoice::SetUpFolder { initialize, repository, github, .. } = &pick.choice {
                folder.initialize = *initialize;
                folder.repository.clone_from(repository);
                if github.is_some() {
                    linking = Some(folder.clone());
                }
            }
            if linking.is_none() {
                return can_link.then(|| self.link_button(&format!("project-folder-{index}"), folder, cx));
            }
        }
        Some(
            look::icon_button(
                format!("edit-project-repository-{index}"),
                ButtonKind::Quiet,
                ControlSize::Small,
                Lucide::Pencil,
            )
            .tooltip("Edit repository")
            .off(self.state.adding())
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(folder) = &linking {
                    cx.stop_propagation();
                    this.page = Page::Link(folder.clone());
                    cx.notify();
                } else {
                    this.new_repository(None, Some(index), window, cx);
                }
            }))
            .into_any_element(),
        )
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
        let progress = self.progress.as_ref().and_then(|watch| watch.fresh().ok().flatten());
        let step = if self.page.choosing() {
            None
        } else if let Some(progress) = &progress {
            progress.steps.get(index)
        } else {
            self.state.step_at(index)
        };
        if !matches!(pick.choice, RepositoryChoice::Github { .. }) {
            let path = row.id.clone();
            let action = self.action(&pick, index, cx);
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
                .draw(step, picture, (remove, action), window, cx)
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
        row.draw(step, picture, (None, None), window, cx)
            .off(self.state.adding())
            .on_click(cx.listener(move |this, _, window, cx| this.choose(pick.clone(), window, cx)))
            .into_any_element()
    }

    pub(super) fn no_account(&self) -> AnyElement {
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

fn folder_tooltip(path: &str, folder: Option<&protocol::client::records::ProjectFolder>) -> String {
    let path = folder.map_or(path, |f| f.path.as_str());
    match folder.and_then(|f| f.state) {
        Some(FolderState::OutsideGit) => {
            format!("{path}\nRoundhouse will set up Git here. Only committed files appear in workspaces.")
        }
        Some(FolderState::NoCommits) => format!("{path}\nNo commits yet. Only committed files appear in workspaces."),
        Some(FolderState::HasCommits | FolderState::Unknown) | None => path.to_owned(),
    }
}
