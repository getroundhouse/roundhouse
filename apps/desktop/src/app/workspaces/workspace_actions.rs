use client_core::records::Snapshot;
use gpui_kit::{AppContext as _, Context, Window};
use in_view::InView;
use protocol::client::new_workspace::NewWorkspaceCreate;
use protocol::client::workspaces::{WorkspaceArchive, WorkspaceRegenerateTitle, WorkspaceRename, WorkspaceRestore};
use protocol::model::{Project, ProjectId, WorkspaceId, WorkspaceStatus};

use super::super::AppView;
use super::{in_view, made};
use crate::asking::{self, Question};
use crate::busy::Busy;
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
        if !self.panes.contains_key(&id) {
            let (true, Some(shown)) = (self.is_connected(), self.records.in_workspace(&id)) else { return };
            // Only for one the sidebar lists, which one being archived is until it's gone.
            if !crate::sidebar::lists(shown.workspace()) {
                return;
            }
            let Some(records) = self.feed() else { return };
            let (conversations, tool_sign_in) = (self.conversations.clone(), self.tool_sign_in.clone());
            let linked = self.linked.clone();
            let of_hub = OfHub { linked, records, conversations, tool_sign_in };
            let chat = self.chat_to_show.take_if(|(at, ..)| *at == id).map(|(_, chat, proposal)| (chat, proposal));
            let pane = cx.new(|cx| WorkspacePane::new(of_hub, shown, chat, window, cx));
            let (busy, retitling) = (self.busy.clone(), self.retitling.contains(&id));
            pane.update(cx, |pane, cx| {
                pane.set_busy(busy, cx);
                pane.set_retitling(retitling, cx);
            });
            let shown_id = id.clone();
            cx.subscribe_in(&pane, window, move |t, pane, event: &PaneEvent, window, cx| match event.clone() {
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
                PaneEvent::GoTo(client_ui::Destination::Project(id)) => t.reveal_project(&id, cx),
                PaneEvent::GoTo(client_ui::Destination::Workspace(id)) => t.open_workspace(id, cx),
                PaneEvent::GoTo(client_ui::Destination::Chat(at, chat)) => t.open_chat(at, chat, None, window, cx),
                PaneEvent::GoTo(client_ui::Destination::Proposal(at, chat, proposal)) => {
                    t.open_chat(at, chat, Some(proposal), window, cx);
                }
                PaneEvent::OpenGit => {
                    t.present(cx, |t, window, cx| t.open_settings_at(Some(PageId::Git), window, cx));
                }
            })
            .detach();
            self.panes.insert(id.clone(), pane);
        }
        // Only with a connection. Without one, `refresh` catches it up once there is one.
        if let Some(pane) = self.selected_pane() {
            pane.update(cx, WorkspacePane::shown);
        }
        self.read_on_screen(window.is_window_active(), cx);
        self.focus_pane(id, window, cx);
        self.jump_when_ready(cx);
        cx.notify();
    }

    /// Home's project while Home shows, or else the selected workspace's, or the first project.
    pub fn current_project(&self) -> Option<ProjectId> {
        let home = self.home_project().filter(|_| self.home_showing());
        let selected = self.selected().and_then(|id| self.records.workspace(id));
        let selected = selected.map(|w| &w.project_id);
        home.or(selected).or_else(|| self.records.projects().first().map(|r| &r.id)).cloned()
    }

    pub(crate) fn new_workspace_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.current_project() {
            self.open_new_workspace(project, window, cx);
        }
    }

    pub(crate) fn project(&self, id: &ProjectId) -> Option<&Project> {
        self.records.project(id)
    }

    /// One on its way back shows once it's there.
    pub(crate) fn open_workspace(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        match self.status_of(&id) {
            Some(WorkspaceStatus::Archived) => self.restore(id, cx),
            Some(WorkspaceStatus::Restoring) => {}
            Some(_) | None => self.select(id, cx),
        }
    }

    pub(super) fn status_of(&self, id: &WorkspaceId) -> Option<WorkspaceStatus> {
        self.records.workspace(id).map(|w| w.status)
    }

    pub(super) fn can_create(&self) -> bool {
        self.is_connected() && self.busy.is_free()
    }

    /// Nothing typed is lost: if the workspace couldn't be made, the prompt goes back to the dialog, and if the prompt
    /// couldn't be sent, it goes to the chat's composer. Returns the request when a workspace can't be made now.
    pub fn create_workspace(&mut self, request: Request, cx: &mut Context<Self>) -> Result<(), Box<Request>> {
        if !self.can_create() {
            return Err(Box::new(request));
        }
        let asked_from = self.in_view();
        self.set_busy(Busy::Creating(request.project.clone()), cx);
        cx.notify();
        // Once what Create had the hub keep is kept, so the hub makes the workspace from what was asked for.
        let asked =
            NewWorkspaceCreate { made_of: request.made_of.clone(), client_request_id: client_core::new_request_id() };
        let creating = self.linked.ask_once_kept(asked);
        cx.spawn(async move |this, cx| {
            let made = made::taken(request, creating.recv().await);
            let _ = this.update(cx, |t, cx| {
                t.set_busy(Busy::Free, cx);
                t.made(made, &asked_from, cx);
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    pub(super) fn in_view(&self) -> InView {
        InView { selected: self.selected().cloned(), main: self.main, settings: self.settings_open() }
    }

    /// Where the person went meanwhile stays as it is, since that's where they chose to be, unless the prompt couldn't
    /// be sent, which goes to the new chat's composer for them to see.
    pub(super) fn made(&mut self, made: made::Made, asked_from: &InView, cx: &mut Context<Self>) {
        let made::Made { workspace, session, unsent } = made;
        let made_id = workspace.map(|workspace| workspace.id);
        let chat = session.map(|session| session.id);
        if made_id.is_some() {
            self.read_records(cx);
        }
        let stayed = |id: &WorkspaceId| asked_from.still(&self.in_view(), id);
        if let Some(id) = made_id.clone().filter(|id| stayed(id) || unsent.is_some()) {
            self.select(id, cx);
        }
        let Some(unsent) = unsent else { return };
        self.show_error(unsent.failed.failed(&unsent.error), cx);
        let made::Unsent { given_back, mode, .. } = unsent;
        // To the dialog if nothing was made, or if the hub still keeps it there.
        let in_the_dialog = given_back.as_ref().is_some_and(|given_back| given_back.in_the_dialog);
        let (Some(id), false) = (made_id, in_the_dialog) else {
            if let Some(given_back) = given_back {
                self.give_back_to_dialog(given_back, mode, cx);
            }
            return;
        };
        // To the new chat's composer, or without one, to the first chat the pane shows, which the pane makes itself.
        // After the pane is made, which selecting the workspace put off until just after this. One the hub put in the
        // new chat's composer is there already.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |t, cx| match (t.panes.get(&id).cloned(), given_back) {
                (Some(pane), given_back) => pane.update(cx, |pane, cx| {
                    if let Some(made::GivenBack { prompt, .. }) = given_back {
                        pane.give_back(chat.as_ref(), prompt, cx);
                    }
                    if mode.is_some_and(|mode| mode.plan) {
                        pane.plan_given_back(chat.as_ref(), cx);
                    }
                }),
                (None, Some(given_back)) => t.give_back_to_dialog(given_back, mode, cx),
                (None, None) => {}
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
        let renaming = self.linked.ask(WorkspaceRename { id, title });
        cx.spawn(async move |this, cx| {
            if let Err(e) = renaming.recv().await {
                let _ = this.update(cx, |t, cx| t.show_error(Renaming::Workspace.failed(&e), cx));
            }
        })
        .detach();
    }

    /// Asking again before the answer does nothing.
    pub fn regenerate_title(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        if !self.is_connected() {
            return;
        }
        if !self.retitling.insert(id.clone()) {
            return;
        }
        self.tell_retitling(&id, cx);
        let asking = self.linked.ask(WorkspaceRegenerateTitle { id: id.clone() });
        cx.spawn(async move |this, cx| {
            let retitled = asking.recv().await;
            let _ = this.update(cx, |t, cx| {
                t.retitling.remove(&id);
                t.tell_retitling(&id, cx);
                // With the title it was given, in the same frame as what's said of it while it waited goes.
                match retitled {
                    Ok(_) => t.read_records(cx),
                    Err(e) => t.show_error(rename::regenerating_failed(&e), cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn tell_retitling(&self, id: &WorkspaceId, cx: &mut Context<Self>) {
        let retitling = self.retitling.contains(id);
        if let Some(pane) = self.panes.get(id) {
            pane.update(cx, |pane, cx| pane.set_retitling(retitling, cx));
        }
        cx.notify();
    }

    /// Does nothing while the app is making, archiving or restoring a workspace, so a key pressed twice archives once.
    pub fn archive(&mut self, id: WorkspaceId, force: bool, cx: &mut Context<Self>) {
        if !self.is_connected() || !self.busy.is_free() || self.status_of(&id) != Some(WorkspaceStatus::Ready) {
            return;
        }
        self.set_busy(Busy::Moving, cx);
        let archiving = self.linked.ask(WorkspaceArchive { id: id.clone(), force });
        cx.spawn(async move |this, cx| {
            let result = archiving.recv().await;
            let _ = this.update(cx, |t, cx| {
                t.set_busy(Busy::Free, cx);
                match result {
                    // As it's being archived, in the same frame as the buttons that archive come back.
                    Ok(_) => t.read_records(cx),
                    Err(e) => match e.would_lose().filter(|_| !force) {
                        Some(reason) => t.confirm_forced_archive(id.clone(), reason, cx),
                        None => t.show_error(client_core::refusals::couldnt("archive", &e), cx),
                    },
                }
                cx.notify();
            });
        })
        .detach();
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

    pub fn restore(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        if !self.is_connected() || !self.busy.is_free() || self.status_of(&id) != Some(WorkspaceStatus::Archived) {
            return;
        }
        self.set_busy(Busy::Moving, cx);
        let restoring = self.linked.ask(WorkspaceRestore { id });
        cx.spawn(async move |this, cx| {
            let result = restoring.recv().await;
            let _ = this.update(cx, |t, cx| {
                t.set_busy(Busy::Free, cx);
                match result {
                    Ok(workspace) => {
                        t.read_records(cx);
                        t.select(workspace.id, cx);
                    }
                    Err(e) => t.show_error(client_core::refusals::couldnt("restore", &e), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What the one being archived or restored says in place of its button is its record's to say.
    pub(super) fn set_busy(&mut self, busy: Busy, cx: &mut Context<Self>) {
        for pane in self.panes.values() {
            pane.update(cx, |pane, cx| pane.set_busy(busy.clone(), cx));
        }
        self.busy = busy;
        cx.notify();
    }

    /// A pane's chats close with it, and each lets go of what it followed of its session.
    pub(in super::super) fn drop_hidden_panes(&mut self, records: &Snapshot) {
        self.panes.retain(|id, _| records.workspace(id).is_some_and(|w| w.status != WorkspaceStatus::Archived));
    }
}
