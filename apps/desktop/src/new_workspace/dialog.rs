use std::path::PathBuf;
use std::rc::Rc;

use client_core::hints::Field;
use client_core::records::Snapshot;
use client_core::{Agents, FileToSend, FilesFor};
use client_ui::{ModelCheck, plan_mode};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla, Pixels,
    Subscription, Window, px,
};
use keeping::Keeping;
use protocol::attachment::Attachment;
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Effort;
use protocol::model::{AgentDescription, AgentKind, AttachmentId, ModelName, ProjectId, RepositoryId};
use protocol::prompt::Prompt;

use super::{Request, keeping};
use crate::attached;
use crate::attached::{Attachments, joined};

/// Wide enough for a few lines of a task's description, and narrower than the transcript's column.
const WIDTH: Pixels = px(720.0);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) projects: Vec<(ProjectId, String)>,
    pub(crate) can_create: bool,
    pub(crate) agents: Agents,
    pub(crate) models: ModelsOffered,
}

/// Tells two offers apart only by their lists of models.
#[derive(Clone, Debug, Default)]
pub(crate) struct ModelsOffered(pub(crate) Snapshot);

impl PartialEq for ModelsOffered {
    fn eq(&self, other: &Self) -> bool {
        !self.0.changes_since(&other.0).model_lists() && self.0.all_repositories() == other.0.all_repositories()
    }
}

impl Eq for ModelsOffered {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DialogEvent {
    /// Asks to create the workspace, sent only while the app could make one. It takes the request with
    /// [`NewWorkspaceDialog::take_request`].
    Create,
    Error(String),
}

pub struct NewWorkspaceDialog {
    pub(super) model_lookup: client_ui::FollowedModels,
    pub(super) project: ProjectId,
    pub(super) repository: Option<RepositoryId>,
    pub(super) offer: Offer,
    pub(super) prompt: Entity<TextareaState>,
    pub(super) dictation: Entity<dictation_ui::Field>,
    /// The draft outlives the dialog, so retaining it alone doesn't say whether its input can take focus.
    shown: bool,
    /// `None` until then, which is what the first chat's agent starts a chat with.
    pub(super) chosen_agent: Option<AgentKind>,
    pub(super) model: Option<ModelName>,
    pub(super) effort: Option<Effort>,
    /// `None` is the one its agent starts a chat in, unless plan mode is turned on, and then its agent's plan mode.
    pub(super) mode: Option<ApprovalMode>,
    pub(super) attached: Attachments,
    pub(super) keeping: Keeping,
    pub(super) _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DialogEvent> for NewWorkspaceDialog {}

pub(crate) fn open(
    dialog: &Entity<NewWorkspaceDialog>,
    closed: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let (shown, closed) = (dialog.clone(), Rc::new(closed));
    look::open_plain_dialog(window, cx, move |_, _| {
        let (closing, closed) = (shown.clone(), closed.clone());
        look::plain_dialog(shown.clone(), WIDTH)
            // Enter in the prompt creates, and Create closes the dialog once it can act, so Enter pressed
            // while it waits leaves the dialog open.
            .on_confirm(|_, _| false)
            .on_close(move |window, cx| {
                closing.update(cx, NewWorkspaceDialog::closed);
                closed(window, cx);
            })
    });
    // After opening, which focuses the dialog itself.
    dialog.update(cx, |dialog, cx| {
        dialog.shown = true;
        dialog.follow_models(ModelCheck::Open, cx);
        dialog.dictation.update(cx, |field, cx| field.set_enabled(true, cx));
        dialog.prompt.update(cx, |prompt, cx| prompt.focus(window, cx));
    });
}

impl NewWorkspaceDialog {
    pub(crate) fn is_shown(&self) -> bool {
        self.shown
    }

    pub(crate) fn closed(&mut self, cx: &mut Context<Self>) {
        self.shown = false;
        self.dictation.update(cx, |field, cx| field.set_enabled(false, cx));
    }

    fn dictation_about(&self, cx: &App) -> dictation_ui::About {
        let typed = self.prompt.read(cx).text().to_string();
        let attached = self.attached.names();
        let chosen_repo = self.offer.projects.iter().find(|(id, _)| id == &self.project).map(|(_, name)| name.as_str());
        let projects = self.offer.projects.iter().map(|(_, name)| name.as_str()).collect();
        let field = Field::NewWorkspace { typed: &typed, attached: &attached, chosen_repo, repos: projects };
        dictation_ui::About::new(dictation_ui::Within::default(), field.picked())
    }

    pub(crate) fn new(
        project: ProjectId,
        offer: Offer,
        keeping: Keeping,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let prompt = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 16)
                .submit_on_enter(true)
                .placeholder("What do you want to work on?")
        });
        let typed = cx.subscribe_in(&prompt, window, |this, _, event: &InputEvent, _, cx| match event {
            InputEvent::PressEnter { shift: false, .. } => this.create(cx),
            InputEvent::Change => this.keep(false, cx),
            InputEvent::PressEnter { shift: true, .. } | InputEvent::Focus | InputEvent::Blur => {}
        });
        let on_event =
            |this: &mut Self, event: &dictation_ui::Event, _: &mut Window, cx: &mut Context<Self>| match event {
                dictation_ui::Event::Ended { submit: true } => this.create(cx),
                dictation_ui::Event::Ended { submit: false } | dictation_ui::Event::Started => {}
                dictation_ui::Event::Error(message) => cx.emit(DialogEvent::Error(message.clone())),
            };
        let place = dictation_ui::Place::NewWorkspace;
        let (dictation, [dictated, live]) =
            dictation_ui::Field::attach(&prompt, place, true, Self::dictation_about, on_event, window, cx);
        let readiness = crate::dictating::observe(cx, |_, cx| cx.notify());
        // The kit gives a dialog the focus when what had it stops being drawn, as the microphone does once dictation
        // starts or its card goes, and the prompt takes it from there, so typing and Escape still reach it. This runs
        // after the kit's listener, since the dialog is made after the window's root. Where the kit leaves focus on
        // nothing, as while a dialog closes, so is it left here.
        let refocus = cx.on_focus_lost(window, |this, window, cx| {
            if this.shown && window.focused(cx).is_some() {
                this.prompt.update(cx, |prompt, cx| prompt.focus(window, cx));
            }
        });
        let (model, effort, mode, attached) = (None, None, None, Attachments::default());
        Self {
            project,
            repository: None,
            offer,
            prompt,
            model_lookup: client_ui::FollowedModels::default(),
            dictation,
            shown: false,
            chosen_agent: None,
            model,
            effort,
            mode,
            attached,
            keeping,
            _subscriptions: vec![typed, dictated, live, readiness, refocus],
        }
    }

    pub(crate) fn set_offer(&mut self, offer: Offer, cx: &mut Context<Self>) {
        self.bring_back_on_a_new_round(cx);
        if offer != self.offer {
            self.offer = offer;
            cx.notify();
        }
    }

    pub(crate) fn set_project(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        if project != self.project {
            self.project = project;
            self.repository = None;
            self.follow_models(ModelCheck::Follow, cx);
            self.keep(true, cx);
            cx.notify();
        }
    }

    pub(super) fn selected_repository(&self) -> Option<RepositoryId> {
        let mut repos = self.offer.models.0.repositories(&self.project);
        self.repository
            .clone()
            .filter(|id| repos.any(|repo| repo.id == *id))
            .or_else(|| self.offer.models.0.repositories(&self.project).next().map(|repo| repo.id.clone()))
    }

    pub(super) fn select_repository(&mut self, id: RepositoryId, cx: &mut Context<Self>) {
        self.repository = Some(id);
        self.follow_models(ModelCheck::Follow, cx);
        self.keep(true, cx);
        cx.notify();
    }

    pub(super) fn create(&mut self, cx: &mut Context<Self>) {
        if self.can_create() {
            // Creating without a first prompt is valid too, so even an empty recording must finish this action.
            if self.dictation.update(cx, |field, cx| field.finish_before_submit(true, cx)) {
                return;
            }
            cx.emit(DialogEvent::Create);
        }
    }

    pub(super) fn can_create(&self) -> bool {
        self.offer.can_create
            && self.base_agent().is_none_or(|agent| !agent.discovers_models() || self.selection_available())
    }

    /// Keeps the project, repository, model and effort for the next workspace. The hub goes on keeping what's asked for
    /// until the new workspace's first chat has it, and emptying the prompt here isn't a change the hub hears of.
    pub(crate) fn take_request(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Request {
        if self.base_agent().is_some_and(AgentDescription::discovers_models) {
            (self.model, self.effort) = self.to_run();
        }
        self.keep(true, cx);
        let made_of = self.to_keep(cx);
        let text = self.prompt.read(cx).text().to_string();
        self.dictation.update(cx, |field, cx| field.sent(dictation_ui::Within::default(), text.clone(), cx));
        self.prompt.update(cx, |field, cx| field.set_value("", window, cx));
        let (project, (model, effort)) = (self.project.clone(), self.to_run());
        let mode = self.mode.take();
        let files = self.attached.take();
        let coming_back = self.stop_bringing_back();
        cx.notify();
        let agent = self.chosen_agent.unwrap_or_else(|| self.offer.agents.for_new_chat());
        let prompt = Prompt::carrying(text, files);
        Request { project, prompt, coming_back, agent, model, effort, mode, made_of }
    }

    /// Puts `prompt` back in the dialog, before anything typed or attached since, so nothing is lost. Files still
    /// coming back from the hub are read back.
    pub(crate) fn give_back(
        &mut self,
        prompt: Prompt<FileToSend>,
        coming_back: Vec<Attachment>,
        mode: Option<ApprovalMode>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Prompt { text, files, .. } = prompt;
        if mode.is_some_and(|mode| mode.plan) {
            self.plan(true);
        }
        for problem in self.attached.put_back(files) {
            cx.emit(DialogEvent::Error(problem));
        }
        self.bring_back_too(coming_back, cx);
        if !text.is_empty() {
            let text = joined(text, &self.prompt.read(cx).text().to_string());
            self.prompt.update(cx, |prompt, cx| prompt.set_value(text, window, cx));
        }
        self.keep(true, cx);
        cx.notify();
    }

    /// Leaves text to the prompt. Returns whether it took it.
    pub(super) fn paste(item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        let Some(reading) = attached::pasted(item) else { return false };
        attached::read_into(reading, cx, |t| &mut t.attached, Self::attached);
        true
    }

    pub(super) fn attach_paths(paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        attached::read_paths_into(paths, cx, |t| &mut t.attached, Self::attached);
    }

    pub(super) fn attached(&mut self, problems: Vec<String>, cx: &mut Context<Self>) {
        self.keep(true, cx);
        for problem in problems {
            cx.emit(DialogEvent::Error(problem));
        }
    }

    /// The hub lets go of it once what's kept no longer names it.
    pub(super) fn remove_attached(&mut self, id: &AttachmentId, cx: &mut Context<Self>) {
        let kept_in = self.attached.remove(id);
        self.keep(true, cx);
        if kept_in == Some(FilesFor::NewWorkspace) {
            self.let_go_of(std::slice::from_ref(id));
        }
        cx.notify();
    }

    pub(super) fn planning(&self) -> bool {
        self.mode.is_some_and(|mode| mode.plan)
    }

    pub(super) fn can_plan(&self) -> bool {
        self.base_agent().is_some_and(|agent| agent.plan_mode().is_some())
    }

    pub(super) fn plan(&mut self, planning: bool) {
        self.mode = if planning { self.base_agent().and_then(AgentDescription::plan_mode) } else { None };
    }

    /// The line under the project is the edge too. In plan mode a dialog's own line would hardly show on copper.
    pub(super) fn colors(&self, cx: &App) -> (Hsla, Hsla) {
        plan_mode::colors(self.planning(), look::colors(cx).edge, cx)
    }

    pub(super) fn toggle_plan_mode(&mut self, cx: &mut Context<Self>) {
        self.plan(!self.planning());
        self.keep(true, cx);
        cx.notify();
    }
}

impl Focusable for NewWorkspaceDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.prompt.focus_handle(cx)
    }
}

#[cfg(any(test, feature = "testing"))]
impl NewWorkspaceDialog {
    pub fn project(&self) -> &ProjectId {
        &self.project
    }

    pub fn prompt_text(&self, cx: &App) -> String {
        self.prompt.read(cx).text().to_string()
    }

    pub fn attached_names(&self) -> Vec<String> {
        self.attached.names()
    }

    pub fn chosen(&self) -> Option<(ModelName, Effort)> {
        self.shown()
    }

    pub fn mode(&self) -> Option<ApprovalMode> {
        self.mode
    }

    pub fn choose_effort(&mut self, effort: Effort, cx: &mut Context<Self>) {
        self.effort = Some(effort);
        self.keep(true, cx);
        cx.notify();
    }
}
