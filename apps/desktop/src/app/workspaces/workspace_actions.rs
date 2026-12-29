use client_core::records::Snapshot;
use client_ui::CommandHandle;
use gpui_kit::{App, AppContext as _, Context, Window};
use in_view::InView;
use protocol::client::new_workspace::NewWorkspaceCreate;
use protocol::client::workspaces::{
    WorkspaceArchive, WorkspaceRegenerateTitle, WorkspaceRename, WorkspaceRestore, WorkspacesClient,
};
use protocol::model::{Project, ProjectId, SessionId, WorkspaceId, WorkspaceStatus};

use super::super::AppView;
use super::{in_view, made};
use crate::asking::{self, Question};
use crate::new_workspace::Request;
use crate::rename;
use crate::rename::Renaming;
use crate::settings::PageId;
use crate::workspace_pane::{OfHub, PaneEvent, WorkspacePane};

impl AppView {
    pub(in super::super) fn make_selected_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected().cloned() else { return };
        if self.archived.is_some() {
            return;
        }
        self.ensure_pane(id.clone(), window, cx);
        if let Some(pane) = self.selected_pane() {
            pane.update(cx, WorkspacePane::shown);
        }
        self.read_on_screen(window.is_window_active(), cx);
        self.focus_pane(id, window, cx);
        self.jump_when_ready(cx);
        cx.notify();
    }

    fn ensure_pane(&mut self, id: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panes.contains_key(&id) {
            let (true, Some(shown)) = (self.is_connected(), self.records.in_workspace(&id)) else { return };
            // Only for one the sidebar lists, which one being archived is until it's gone.
            if !crate::sidebar::lists(shown.workspace()) {
                return;
            }
            let Some(records) = self.feed() else { return };
            let (conversations, tool_sign_in) = (self.conversations.clone(), self.tool_sign_in.clone());
            let linked = self.linked.clone();
            let machine = self.hub.remote.as_ref().map_or(crate::names::THIS_MACHINE, |hub| &hub.hub_name).to_owned();
            let workspace_change = self.workspace_change.clone();
            let of_hub = OfHub { linked, machine, records, conversations, tool_sign_in, workspace_change };
            let retitling = self.retitling(&id, cx);
            let chat = self.chat_to_show.take_if(|(at, ..)| *at == id).map(|(_, chat, proposal)| (chat, proposal));
            let pane = cx.new(|cx| WorkspacePane::new(of_hub, shown, &retitling, chat, window, cx));
            let shown_id = id.clone();
            cx.subscribe_in(&pane, window, move |t, pane, event: &PaneEvent, window, cx| match event.clone() {
                PaneEvent::CommentRecovery { away } => t.comment_changed(&shown_id, away, cx),
                PaneEvent::Error(message) => t.show_error(message, cx),
                PaneEvent::Archive(id, force) => t.archive(id, force, cx),
                PaneEvent::RegenerateTitle(id) => t.regenerate_title(id, cx),
                PaneEvent::Showing => {
                    t.tell_of_needs(cx);
                    // Only the pane on screen moves focus, since what's in a pane behind it isn't drawn. It's on screen
                    // while the app reconnects too.
                    if t.pane_to_draw().as_ref() == Some(pane) {
                        t.focus_pane(shown_id.clone(), window, cx);
                        t.jump_when_ready(cx);
                    }
                }
                PaneEvent::Present(present) => t.present(cx, move |_, window, cx| present(window, cx)),
                PaneEvent::GoTo(target) => t.go_to(target, window, cx),
                PaneEvent::ManageModels(chat, level) => {
                    let models = crate::settings::ModelPage::Chat(chat, level);
                    t.present(cx, move |t, window, cx| t.open_settings_at(Some(PageId::Models(models)), window, cx));
                }
                PaneEvent::ViewDraft(project) => t.open_new_workspace(project, window, cx),
                PaneEvent::OpenGit => {
                    t.present(cx, |t, window, cx| t.open_settings_at(Some(PageId::Git), window, cx));
                }
            })
            .detach();
            self.panes.insert(id, pane);
        }
    }

    /// Home's project while Home shows, or else the selected workspace's, or the first project.
    pub fn current_project(&self) -> Option<ProjectId> {
        let home = self.home_project().filter(|_| self.home_showing());
        let selected = self.selected().and_then(|id| self.records.workspace(id));
        let selected = selected.map(|w| &w.project_id);
        home.or(selected)
            .filter(|id| self.records.project(id).is_some_and(|p| p.archived_at_ms.is_none()))
            .or_else(|| self.records.projects().first().map(|r| &r.id))
            .cloned()
    }

    pub(crate) fn new_workspace_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.sidebar_filter(cx).or_else(|| self.current_project()) {
            self.open_new_workspace(project, window, cx);
        }
    }

    pub(crate) fn project(&self, id: &ProjectId) -> Option<&Project> {
        self.records.project(id)
    }

    fn status_of(&self, id: &WorkspaceId) -> Option<WorkspaceStatus> {
        self.records.workspace(id).map(|w| w.status)
    }

    pub fn is_free(&self, cx: &App) -> bool {
        !self.workspace_change.status(cx).is_waiting()
    }

    pub fn creating_in(&self, cx: &App) -> Option<&ProjectId> {
        self.created_in.as_ref().filter(|_| !self.is_free(cx))
    }

    pub(super) fn can_create(&self, cx: &App) -> bool {
        self.is_connected() && self.is_free(cx)
    }

    /// Nothing typed is lost: if the workspace couldn't be made, the prompt goes back to New workspace, and if the
    /// prompt couldn't be sent, it goes to the chat's composer. Returns the request when a workspace can't be made now.
    pub fn create_workspace(&mut self, request: Request, cx: &mut Context<Self>) -> Result<(), Box<Request>> {
        self.create_with_id(request, self.linked.new_workspace_id(), cx)
    }

    pub(super) fn create_with_id(
        &mut self,
        request: Request,
        workspace_id: Option<WorkspaceId>,
        cx: &mut Context<Self>,
    ) -> Result<(), Box<Request>> {
        if !self.can_create(cx) {
            return Err(Box::new(request));
        }
        let Some(tasks) = crate::runtime::tasks(cx) else { return Err(Box::new(request)) };
        let asked_from = self.in_view();
        self.created_in = Some(request.project.clone());
        let asked = NewWorkspaceCreate {
            section: request.section.clone(),
            made_of: request.made_of.clone(),
            client_request_id: client_core::new_request_id(),
            workspace_id,
        };
        let (this, handle) = (cx.weak_entity(), self.window);
        self.workspace_change.start_outcome(
            || self.linked.create_after_drafts(&tasks, asked),
            move |answer, cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |t, cx| {
                        let made = made::taken(request, answer);
                        t.made(made, &asked_from, window, cx);
                    });
                });
            },
            cx,
        );
        Ok(())
    }

    pub(super) fn in_view(&self) -> InView {
        InView { selected: self.selected().cloned(), main: self.main, settings: self.settings_open() }
    }

    fn hand_off(
        &mut self,
        id: &WorkspaceId,
        page: gpui_kit::Entity<crate::new_workspace::NewWorkspacePane>,
        unsent: &mut Option<made::Unsent>,
        first: Option<(&SessionId, bool)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let problem = unsent.as_ref().map(|u| {
            if u.given_back.is_some() {
                crate::workspace_pane::FirstIssue::Transfer
            } else {
                crate::workspace_pane::FirstIssue::Unsent { message: u.failed.failed(&u.error), next: None }
            }
        });
        self.ensure_pane(id.clone(), window, cx);
        if let Some(pane) = self.panes.get(id) {
            let visible = self.starting_workspace() && !self.settings_open() && self.visible;
            pane.update(cx, |pane, cx| {
                // Another device may already have started a second chat.
                if let Some((chat, _)) = first
                    && pane.session().is_none_or(|active| &active.id != chat)
                    && pane.sessions().iter().any(|session| &session.id == chat && session.is_open())
                {
                    pane.activate(chat.clone(), cx);
                }
                if let Some((chat, true)) = first
                    && let Some(view) = pane.transcript()
                {
                    view.update(cx, |t, _| t.first_prompt_saved(chat));
                }
                pane.starting(page, problem, visible, cx);
            });
        }
        if let Some(request) = unsent.as_mut().and_then(|u| u.given_back.take()) {
            let draft = self.draft_page(request.project.clone(), window, cx);
            draft.update(cx, |page, cx| page.give_back(request, window, cx));
        }
    }

    /// Only a start still on screen should replace it. A failed prompt doesn't change where the person went.
    pub(super) fn made(&mut self, made: made::Made, asked_from: &InView, window: &mut Window, cx: &mut Context<Self>) {
        let made::Made { workspace, section, session, prompt_saved, mut unsent } = made;
        let made_id = workspace.map(|workspace| workspace.id);
        let chat = session.map(|session| session.id);
        if made_id.is_some() {
            self.read_records(cx);
        }
        let on_start = asked_from.main == crate::app::home::Main::Starting && self.starting.is_some();
        let stayed = |id: &WorkspaceId| asked_from.still(&self.in_view(), id);
        let select = made_id
            .clone()
            .filter(|id| if on_start { self.starting_workspace() && !self.settings_open() } else { stayed(id) });
        if on_start
            && let Some(id) = made_id.clone()
            && let Some(start) = self.starting.take()
        {
            self.hand_off(&id, start.page, &mut unsent, chat.as_ref().map(|id| (id, prompt_saved)), window, cx);
            if self.starting_workspace() {
                self.main = crate::app::home::Main::Workspace;
                if self.settings_open() {
                    self.focus_once_closed = self.selected().cloned();
                }
            }
        }
        if let Some(id) = select {
            if let Some(section) = section {
                self.expand_section(section, cx);
            }
            self.select(id, cx);
        }
        let Some(unsent) = unsent else { return };
        let message = if unsent.error.no_response() {
            "Couldn’t confirm creation. Check the sidebar before starting again.".to_owned()
        } else {
            unsent.failed.failed(&unsent.error)
        };
        if !on_start {
            self.show_error(message.clone(), cx);
        }
        let made::Unsent { given_back, mode, .. } = unsent;
        if let Some(request) = given_back {
            self.restore_start(request, Some(message), window, cx);
            return;
        }
        let Some(id) = made_id.filter(|_| mode.is_some_and(|mode| mode.plan)) else { return };
        // The hub already kept the prompt in the chat. Wait for selection to make its pane.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |t, cx| {
                if let Some(pane) = t.panes.get(&id) {
                    pane.update(cx, |pane, cx| pane.plan_given_back(chat.as_ref(), cx));
                }
            });
        });
    }

    pub fn start_renaming(&mut self, id: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = self.records.workspace(&id).map(|w| w.label().to_string()) else {
            return;
        };
        let this = cx.weak_entity();
        rename::open(Renaming::Workspace, self.linked.clone(), &current, window, cx, move |title, cx| {
            let _ = this.update(cx, |t, cx| t.rename(id.clone(), title, cx));
        });
    }

    pub(super) fn rename(&mut self, id: WorkspaceId, title: String, cx: &mut Context<Self>) {
        let renaming = self.linked.send(|api: WorkspacesClient| api.rename(WorkspaceRename { id, title }));
        cx.spawn(async move |this, cx| {
            if let Some(why) = Renaming::Workspace.failure(renaming.await) {
                let _ = this.update(cx, |t, cx| t.show_error(why, cx));
            }
        })
        .detach();
    }

    /// Asking again before the answer does nothing.
    pub fn regenerate_title(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        if !self.is_connected() {
            return;
        }
        let this = cx.weak_entity();
        self.retitling(&id, cx).start_outcome(
            || self.linked.send_workspace(|api| api.regenerate_title(WorkspaceRegenerateTitle { id })),
            move |answer, cx| {
                let _ = this.update(cx, |t, cx| match answer {
                    Ok(_) => t.read_records(cx),
                    Err(e) => t.show_error(rename::regenerating_failed(&e), cx),
                });
            },
            cx,
        );
    }

    fn retitling(&mut self, id: &WorkspaceId, cx: &mut Context<Self>) -> CommandHandle {
        self.retitling.entry(id.clone()).or_insert_with(|| CommandHandle::new(cx)).clone()
    }

    pub(crate) fn is_retitling(&self, id: &WorkspaceId, cx: &App) -> bool {
        self.retitling.get(id).is_some_and(|command| command.status(cx).is_waiting())
    }

    /// Does nothing while the app is making, archiving or restoring a workspace, so a key pressed twice archives once.
    pub fn archive(&mut self, id: WorkspaceId, force: bool, cx: &mut Context<Self>) {
        if !self.is_connected() || !self.is_free(cx) || self.status_of(&id) != Some(WorkspaceStatus::Ready) {
            return;
        }
        self.created_in = None;
        self.archive_failures.clear(&id, &mut self.notices);
        let request = WorkspaceArchive { id: id.clone(), force };
        let this = cx.weak_entity();
        self.workspace_change.start_outcome(
            || self.linked.send_workspace(|api| api.archive(request)),
            move |answer, cx| {
                let _ = this.update(cx, |t, cx| match answer {
                    Ok(_) => t.read_records(cx),
                    Err(e) => match e.would_lose().filter(|_| !force) {
                        Some(reason) => t.confirm_forced_archive(id, reason, cx),
                        None => t.archive_failed(&id, &e, cx),
                    },
                });
            },
            cx,
        );
    }

    pub(super) fn confirm_forced_archive(&mut self, id: WorkspaceId, reason: &str, cx: &mut Context<Self>) {
        let reason = reason.to_string();
        self.present(cx, move |_, window, cx| {
            let asked = Question {
                id: "archive-anyway",
                title: "Archive anyway?".into(),
                says: reason.clone().into(),
                keep: "Keep working",
                act: "Archive anyway",
                removes: false,
            };
            let (this, id) = (cx.weak_entity(), id.clone());
            asking::ask(asked, window, cx, move |_, cx| {
                let _ = this.update(cx, |t, cx| t.archive(id.clone(), true, cx));
            });
        });
    }

    pub(crate) fn restore(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        if !self.is_connected() || !self.is_free(cx) || self.status_of(&id) != Some(WorkspaceStatus::Archived) {
            return;
        }
        if self.needs_membership(&id, cx) {
            return;
        }
        self.created_in = None;
        let this = cx.weak_entity();
        self.workspace_change.start_outcome(
            || self.linked.send_workspace(|api| api.restore(WorkspaceRestore { id })),
            move |answer, cx| {
                let _ = this.update(cx, |t, cx| match answer {
                    Ok(workspace) => {
                        t.read_records(cx);
                        t.select(workspace.id, cx);
                    }
                    Err(e) => t.show_error(client_core::refusals::couldnt("restore", &e), cx),
                });
            },
            cx,
        );
    }

    /// A pane's chats close with it, and each lets go of what it followed of its session.
    pub(in super::super) fn drop_hidden_panes(&mut self, records: &Snapshot) {
        let shows = |id: &WorkspaceId| records.workspace(id).is_some_and(|w| w.status != WorkspaceStatus::Archived);
        self.panes.retain(|id, _| {
            if shows(id) {
                return true;
            }
            self.notices.clear_comment(id);
            false
        });
        self.retitling.retain(|id, _| shows(id));
    }
}
