use gpui_kit::{App, AppContext as _, Context, Entity, Window};
use protocol::model::{ProjectId, SectionId, WorkspaceId};

use crate::app::AppView;
use crate::app::home::Main;
use crate::new_workspace::{self, Keeping, ModelsOffered, NewWorkspacePane, Offer, StartEvent};

pub(crate) struct Starting {
    pub(crate) id: Option<WorkspaceId>,
    pub(crate) project: ProjectId,
    pub(crate) section: Option<SectionId>,
    pub(crate) title: String,
    pub(in crate::app) page: Entity<NewWorkspacePane>,
    from_home: bool,
}

impl AppView {
    pub(in crate::app) fn start_page(&self) -> Option<Entity<NewWorkspacePane>> {
        match self.main {
            Main::NewWorkspace { .. } => self.new_workspace.clone(),
            Main::Starting => self.starting.as_ref().map(|start| start.page.clone()),
            Main::Home | Main::Workspace => None,
        }
    }

    pub(in crate::app) fn leave_start(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self.start_page() {
            page.update(cx, NewWorkspacePane::closed);
        }
    }

    pub(in crate::app) fn dismiss_start(&mut self, cx: &mut Context<Self>) {
        let Main::NewWorkspace { from_home } = self.main else { return };
        self.leave_start(cx);
        self.main = if from_home { Main::Home } else { Main::Workspace };
        self.read_on_screen_now(cx);
        self.present(cx, Self::focus_what_shows);
        cx.notify();
    }

    pub(crate) fn return_to_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.starting.as_ref().map(|start| start.page.clone()) else { return };
        self.leave_start(cx);
        self.main = Main::Starting;
        page.update(cx, |page, cx| page.focus(window, cx));
        self.read_on_screen(window.is_window_active(), cx);
        cx.notify();
    }

    pub fn open_new_workspace(&mut self, project: ProjectId, window: &mut Window, cx: &mut Context<Self>) {
        self.open_new_workspace_in(project, None, window, cx);
    }

    pub(crate) fn draft_workspace(
        &mut self,
        project: ProjectId,
        prompt: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_new_workspace(project, window, cx);
        if let Some(page) = &self.new_workspace {
            page.update(cx, |page, cx| page.draft(prompt, window, cx));
        }
    }

    pub(crate) fn open_new_workspace_in(
        &mut self,
        project: ProjectId,
        section: Option<SectionId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if look::dialog_open(window, cx) {
            return;
        }
        crate::sides::dismiss(cx);
        let from_home = matches!(self.main, Main::Home | Main::NewWorkspace { from_home: true });
        self.leave_start(cx);
        self.main = Main::NewWorkspace { from_home };
        let page = self.draft_page(project.clone(), window, cx);
        let offer = self.offer(cx);
        page.update(cx, |page, cx| {
            page.section = section;
            page.set_project(project, cx);
            page.set_offer(offer, cx);
            page.focus(window, cx);
        });
        self.read_on_screen(window.is_window_active(), cx);
        cx.notify();
    }

    pub(super) fn draft_page(
        &mut self,
        project: ProjectId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<NewWorkspacePane> {
        if let Some(page) = &self.new_workspace {
            return page.clone();
        }
        let (offer, keeping) = (self.offer(cx), Keeping::new(self.linked.clone()));
        let page = cx.new(|cx| NewWorkspacePane::new(project, offer, keeping, window, cx));
        if self.starting.is_none()
            && let Some(kept) = self.feed().and_then(|feed| feed.snapshot().new_workspace_draft().cloned())
        {
            page.update(cx, |page, cx| page.take_kept(kept, window, cx));
        }
        cx.subscribe_in(&page, window, |t, page, event: &StartEvent, window, cx| match event {
            StartEvent::ManageModels(provider, level) => {
                let models = crate::settings::ModelPage::Workspace(provider.clone(), *level);
                t.open_settings_at(Some(crate::settings::PageId::Models(models)), window, cx);
            }
            StartEvent::Create { empty } => t.create_from(page, *empty, window, cx),
            StartEvent::Dismiss => t.dismiss_start(cx),
            StartEvent::Error(message) => t.show_error(message.clone(), cx),
        })
        .detach();
        self.new_workspace = Some(page.clone());
        page
    }

    fn create_from(
        &mut self,
        page: &Entity<NewWorkspacePane>,
        empty: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Main::NewWorkspace { from_home } = self.main else { return };
        if self.new_workspace.as_ref() != Some(page) || !page.read(cx).ready(empty, cx) || !self.can_create(cx) {
            return;
        }
        let request = page.update(cx, |page, cx| page.take_request(window, cx));
        let id = self.linked.new_workspace_id();
        let start = Starting {
            id: id.clone(),
            project: request.project.clone(),
            section: request.section.clone(),
            title: request
                .prompt
                .text
                .lines()
                .find(|line| !line.trim().is_empty())
                .map_or("New workspace", str::trim)
                .chars()
                .take(80)
                .collect(),
            from_home,
            page: page.clone(),
        };
        if id.is_some() {
            self.expand_project(&request.project, cx);
            if let Some(section) = &request.section {
                self.expand_section(section.clone(), cx);
            }
        }
        self.main = Main::Starting;
        self.starting = Some(start);
        self.new_workspace = None;
        if let Err(request) = self.create_with_id(request, id, cx) {
            self.restore_start(*request, None, window, cx);
        }
        cx.notify();
    }

    pub(super) fn restore_start(
        &mut self,
        request: new_workspace::Request,
        message: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(start) = self.starting.take() {
            if self.starting_workspace() {
                self.main = Main::NewWorkspace { from_home: start.from_home };
            }
            let next = start.page.update(cx, |page, cx| page.refused(window, cx));
            let draft = self.new_workspace.get_or_insert(start.page);
            draft.update(cx, |page, _| page.retrying(message, next));
        }
        if let Some(page) = &self.new_workspace {
            page.update(cx, |page, cx| page.give_back(request, window, cx));
        }
        cx.notify();
    }

    fn offer(&self, cx: &App) -> Offer {
        let projects =
            self.records.projects().iter().map(|project| (project.id.clone(), project.name.clone())).collect();
        let models = ModelsOffered(self.records.clone());
        Offer { projects, can_create: self.can_create(cx), agents: self.records.agents().clone(), models }
    }

    /// Gives the new workspace page what it offers and its kept draft, once the window can be updated, since this can
    /// come while it's being drawn. It comes as the keeper catches up too, which can let it show a change made
    /// elsewhere that it held back.
    pub(in crate::app) fn show_kept_in_draft(&self, cx: &mut Context<Self>) {
        if self.starting.is_some() {
            return;
        }
        let (Some(page), Some(feed), handle) = (self.new_workspace.clone(), self.feed(), self.window) else {
            return;
        };
        let offer = self.offer(cx);
        cx.defer(move |cx| {
            let kept = feed.snapshot().new_workspace_draft().cloned();
            let _ = handle.update(cx, |_, window, cx| {
                page.update(cx, |page, cx| {
                    page.set_offer(offer, cx);
                    if let Some(kept) = kept {
                        page.take_kept(kept, window, cx);
                    }
                });
            });
        });
    }

    pub(in crate::app) fn keep_draft_current(&self, cx: &mut Context<Self>) {
        if let Some(page) = &self.new_workspace {
            let offer = self.offer(cx);
            page.update(cx, |page, cx| page.set_offer(offer, cx));
        }
    }

    /// Only the pane on screen may take focus.
    pub(in crate::app) fn focus_pane(&mut self, id: WorkspaceId, window: &mut Window, cx: &mut App) {
        if !self.visible || !self.workspace_showing() {
            return;
        }
        if look::dialog_open(window, cx) || self.settings_open() {
            self.focus_once_closed = Some(id);
        } else if let Some(pane) = self.panes.get(&id) {
            pane.update(cx, |pane, cx| pane.focus_showing(window, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::hubs::tests::{host, pick, remote};

    #[gpui_kit::test]
    fn a_creation_failure_keeps_its_prompt_without_opening_over_another_hub(cx: &mut gpui_kit::TestAppContext) {
        let (_dir, _runtime, window, host) = host(cx);
        let local = cx.read(|cx| host.read(cx).active());
        let page = cx.update(|cx| {
            window
                .update(cx, |_, window, cx| local.update(cx, |view, cx| view.draft_page("repo".into(), window, cx)))
                .unwrap()
        });
        let other = pick(Some(remote("other")), window, &host, cx);
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    local.update(cx, |view, cx| {
                        view.restore_start(
                            new_workspace::Request::new(
                                "repo".into(),
                                protocol::prompt::Prompt::new("Returned work"),
                                protocol::model::AgentKind::Claude,
                                (None, None),
                                Some(protocol::fixtures::plan_mode()),
                            ),
                            None,
                            window,
                            cx,
                        );
                    });
                })
                .unwrap();
        });
        cx.run_until_parked();
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    assert!(!look::dialog_open(window, cx));
                    assert!(other.read(cx).focus.is_focused(window));
                    assert_eq!(page.read(cx).prompt_text(cx), "Returned work");
                    assert!(!local.read(cx).draft_showing());
                })
                .unwrap();
        });
        pick(None, window, &host, cx);
        cx.read(|cx| assert!(!local.read(cx).draft_showing()));
    }
}
