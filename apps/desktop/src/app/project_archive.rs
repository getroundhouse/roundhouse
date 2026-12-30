//! Confirm against the exact records the person saw. A delayed reply cannot authorize a newer deletion.
use std::cell::Cell;
use std::rc::Rc;

use client_ui::project_archive::ArchivePrompt;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{Anchor, Context, Window};
use look::{ButtonKind, ControlSize};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::client::projects::ProjectsClient;
use protocol::client::records::{AddTo, ArchiveChange, ChangeArchive, ChangeProject, ProjectAdd, ProjectChange};
use protocol::model::{ArchiveFilter, ProjectId, RepositoryId, Rev, WorkspaceId};

use super::AppView;
use crate::settings::{PageId, ProjectAction};

impl AppView {
    pub(super) fn project_action(&mut self, action: ProjectAction, window: &mut Window, cx: &mut Context<Self>) {
        use ProjectAction as A;
        match action {
            A::Manage(id) => self.manage_repositories(Some(id), window, cx),
            A::Remove(id) => self.ask_remove(id, window, cx),
            A::View(id) => {
                self.close_settings(window, cx);
                self.home.search.update(cx, |search, cx| search.set_value("", window, cx));
                self.filter_home(Some(id), cx);
                self.filter_archived_in_home(ArchiveFilter::Only, cx);
                self.open_home(window, cx);
            }
            A::Restore(id) => {
                let Some(project) = self.records.project(&id) else { return };
                self.change_project(
                    ChangeProject { id, expected: project.rev, change: ProjectChange::Restore },
                    window,
                    cx,
                );
            }
            A::Draft(id, prompt) => {
                self.close_settings(window, cx);
                self.draft_workspace(id, prompt, window, cx);
            }
            A::Archive(id) => self.ask_project(id, ArchivePrompt::Archive, window, cx),
            A::Delete(id) => self.ask_project(id, ArchivePrompt::DeleteProject, window, cx),
        }
    }

    fn ask_project(&self, id: ProjectId, prompt: ArchivePrompt, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.records.project(&id) else { return };
        let (name, expected) = (project.name.clone(), project.rev);
        let view = cx.weak_entity();
        look::open_dialog(window, cx, move |_, _| {
            let (view, id) = (view.clone(), id.clone());
            prompt.dialog(&name, "").on_confirm(move |_, cx| {
                let change = if matches!(prompt, ArchivePrompt::DeleteProject) {
                    ProjectChange::Delete
                } else {
                    ProjectChange::Archive { force: matches!(prompt, ArchivePrompt::Busy) }
                };
                let asked = ChangeProject { id: id.clone(), expected, change };
                let _ = view.update(cx, |app, cx| {
                    app.present(cx, move |app, window, cx| app.change_project(asked, window, cx));
                });
                true
            })
        });
    }

    fn change_project(&mut self, asked: ChangeProject, window: &mut Window, cx: &mut Context<Self>) {
        let id = asked.id.clone();
        let archiving = matches!(asked.change, ProjectChange::Archive { .. });
        let open = Rc::new(Cell::new(archiving));
        if archiving {
            let Some(project) = self.records.project(&id) else { return };
            let (name, visible) = (project.name.clone(), open.clone());
            look::open_dialog(window, cx, move |_, _| {
                let visible = visible.clone();
                ArchivePrompt::Archiving.dialog(&name, "").on_close(move |_, _| visible.set(false))
            });
        }
        let change = asked.change.clone();
        let reply = self.linked.ask(asked);
        cx.spawn_in(window, async move |this, cx| {
            let answer = reply.recv().await;
            let _ = this.update_in(cx, |app, window, cx| {
                let showing = open.get();
                if showing {
                    look::close_dialog(window, cx);
                }
                match answer {
                    Ok(_) => {
                        app.read_records(cx);
                        if app.settings_open() && (showing || change == ProjectChange::Restore) {
                            let page = if archiving { PageId::ArchivedProjects } else { PageId::ProjectGeneral(id) };
                            app.open_settings_at(Some(page), window, cx);
                        }
                    }
                    Err(error) if archiving && error.would_lose().is_some() => {
                        app.ask_project(id, ArchivePrompt::Busy, window, cx);
                    }
                    Err(error) if archiving && !error.is_unsupported() => {
                        app.show_error(error.to_string(), cx);
                        app.ask_project(id, ArchivePrompt::Interrupted, window, cx);
                    }
                    Err(error) => app.show_error(error.to_string(), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn ask_remove(&self, repo: RepositoryId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.records.repository(&repo) else { return };
        let Some(project) = self.records.project(&row.project_id) else { return };
        let id = project.id.clone();
        let expected = project.rev;
        let name = project.name.clone();
        let label = self.records.github_name(&row.link).map_or_else(|| row.name.clone(), ToString::to_string);
        let last = self.records.repositories(&id).count() == 1;
        let view = cx.weak_entity();
        look::open_dialog(window, cx, move |_, _| {
            let (view, id, repo) = (view.clone(), id.clone(), repo.clone());
            if !last {
                return ArchivePrompt::Remove.dialog(&name, &label).on_confirm(move |_, cx| {
                    let _ =
                        view.update(cx, |app, cx| app.remove_repository(id.clone(), expected, repo.clone(), false, cx));
                    true
                });
            }
            let (manage, project) = (view.clone(), id.clone());
            let button = look::button("manage", ButtonKind::Quiet, ControlSize::Regular, "Manage repositories")
                .on_click(move |_, window, cx| {
                    look::close_dialog(window, cx);
                    let _ = manage.update(cx, |app, cx| app.manage_repositories(Some(project.clone()), window, cx));
                });
            ArchivePrompt::LastRepository.dialog(&name, "").start(button).on_confirm(move |_, cx| {
                let id = id.clone();
                let _ = view.update(cx, |app, cx| {
                    app.present(cx, move |app, window, cx| app.ask_project(id, ArchivePrompt::Archive, window, cx));
                });
                true
            })
        });
    }

    fn remove_repository(&self, id: ProjectId, expected: Rev, repo: RepositoryId, force: bool, cx: &mut Context<Self>) {
        let project = AddTo::Edit { id: id.clone(), expected, remove: vec![repo.clone()], force };
        let plan = ProjectAdd {
            client_request_id: client_core::new_request_id(),
            project,
            repositories: vec![],
            clones: None,
        };
        let reply = self.linked.send(|api: ProjectsClient| api.add(plan));
        cx.spawn(async move |this, cx| {
            let answer = reply
                .await
                .map_err(client_core::ClientError::from)
                .and_then(|outcome| outcome.into_result().map_err(Into::into));
            let _ = this.update(cx, |app, cx| match answer {
                Ok(_) => app.read_records(cx),
                Err(error) if !force && error.would_lose().is_some() => app.present(cx, move |app, window, cx| {
                    let Some(project) = app.records.project(&id) else { return };
                    let name = project.name.clone();
                    let view = cx.weak_entity();
                    look::open_dialog(window, cx, move |_, _| {
                        let (view, id, repo) = (view.clone(), id.clone(), repo.clone());
                        client_ui::project_archive::remove_unfinished(&name).on_confirm(move |_, cx| {
                            let _ = view.update(cx, |app, cx| {
                                app.remove_repository(id.clone(), expected, repo.clone(), true, cx);
                            });
                            true
                        })
                    });
                }),
                Err(error) => app.show_error(error.to_string(), cx),
            });
        })
        .detach();
    }

    pub(super) fn archive_menu(&self, workspace: &WorkspaceRow, cx: &Context<Self>) -> look::MenuButton {
        let view = cx.weak_entity();
        let request =
            ChangeArchive { id: workspace.id.clone(), expected: workspace.rev, change: ArchiveChange::Delete };
        look::icon_button("archived-workspace-more", ButtonKind::Borderless, ControlSize::Small, Lucide::Ellipsis)
            .accessibility_label("More actions")
            .off(
                !self.is_connected()
                    || !self.is_free(cx)
                    || workspace.status != protocol::model::WorkspaceStatus::Archived,
            )
            .menu(Anchor::TopRight, move |menu, _, _| {
                let (view, request) = (view.clone(), request.clone());
                menu.row(look::menu_row("Delete permanently…").icon(Lucide::Trash).removes().on_choose(
                    move |window, cx| {
                        let (view, request) = (view.clone(), request.clone());
                        look::open_dialog(window, cx, move |_, _| {
                            let (view, request) = (view.clone(), request.clone());
                            ArchivePrompt::DeleteWorkspace.dialog("", "").on_confirm(move |_, cx| {
                                let _ = view.update(cx, |app, cx| app.change_archive(request.clone(), cx));
                                true
                            })
                        });
                    },
                ))
            })
    }

    pub(super) fn needs_membership(&mut self, id: &WorkspaceId, cx: &mut Context<Self>) -> bool {
        let Some(w) = self.records.workspace(id) else { return false };
        let Some(project) = self.records.project(&w.project_id) else { return false };
        let repo = w.repository_id.as_ref().and_then(|id| self.records.repository(id)).filter(|r| r.detached);
        let prompt = match (project.archived_at_ms.is_some(), repo.is_some()) {
            (true, true) => ArchivePrompt::RestoreBoth,
            (true, false) => ArchivePrompt::RestoreProject,
            (false, true) => ArchivePrompt::RestoreRepository,
            (false, false) => return false,
        };
        let name = project.name.clone();
        let label = repo
            .map_or_default(|r| self.records.github_name(&r.link).map_or_else(|| r.name.clone(), ToString::to_string));
        let change = ArchiveChange::Restore { project: project.rev, repository: repo.map(|r| r.id.clone()) };
        let request = ChangeArchive { id: id.clone(), expected: w.rev, change };
        self.present(cx, move |_, window, cx| {
            let view = cx.weak_entity();
            look::open_dialog(window, cx, move |_, _| {
                let (view, request) = (view.clone(), request.clone());
                prompt.dialog(&name, &label).on_confirm(move |_, cx| {
                    let _ = view.update(cx, |app, cx| app.change_archive(request.clone(), cx));
                    true
                })
            });
        });
        true
    }

    fn change_archive(&mut self, request: ChangeArchive, cx: &mut Context<Self>) {
        let deleting = request.change == ArchiveChange::Delete;
        let reply = self.linked.ask(request);
        cx.spawn(async move |this, cx| {
            let result = reply.recv().await;
            let _ = this.update(cx, |app, cx| {
                match result {
                    Ok(workspace) => {
                        app.read_records(cx);
                        if deleting {
                            app.present(cx, AppView::open_home);
                        } else {
                            app.select(workspace.id, cx);
                        }
                    }
                    Err(error) => app.show_error(error.to_string(), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
