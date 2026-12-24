use std::rc::Rc;

use client_core::hints::Field;
use client_core::records::Snapshot;
use client_core::{Agents, FilesFor};
use client_ui::references::Links;
use client_ui::{MessageEditor, MessageOptions, SubscriptionHandle, plan_mode};
use gpui_kit::component::input::InputEvent;
use gpui_kit::{App, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla, Pixels, Subscription, Window, px};
use keeping::Keeping;
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Effort;
use protocol::client::providers::ProvidersClient;
use protocol::model::{AgentDescription, AgentKind, AttachmentId, ModelName, ProjectId, ProviderName, RepositoryId};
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
    ManageModels(ProviderName, Option<protocol::model_scale::ScaleLevelId>),
    Error(String),
}

pub struct NewWorkspaceDialog {
    pub(super) model_picker: Option<gpui_kit::Entity<client_ui::model_selection::Picker>>,
    pub(super) model_lookup: client_ui::FollowedModels,
    pub(super) providers: SubscriptionHandle<protocol::client::providers::Configurations>,
    pub(super) project: ProjectId,
    /// Chosen by the button that opened the dialog, independent of changes to its draft.
    pub(crate) section: Option<protocol::model::SectionId>,
    pub(super) repository: Option<RepositoryId>,
    /// `None` for wherever the project's workspaces run.
    pub(super) provider: Option<ProviderName>,
    pub(super) offer: Offer,
    pub(super) prompt: MessageEditor,
    pub(super) links: Links<()>,
    /// The draft outlives the dialog, so retaining it alone doesn't say whether its input can take focus.
    shown: bool,
    /// `None` until then, which is what the first chat's agent starts a chat with.
    pub(super) chosen_agent: Option<AgentKind>,
    pub(super) model: Option<ModelName>,
    pub(super) effort: Option<Effort>,
    pub(super) level_id: Option<protocol::model_scale::ScaleLevelId>,
    pub(super) speed: Option<protocol::capability::settings::Speed>,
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
        dialog.links.set_shown(true);
        dialog.prompt.dictation.update(cx, |field, cx| field.set_enabled(true, cx));
        dialog.prompt.input.update(cx, |prompt, cx| prompt.focus(window, cx));
    });
}

impl NewWorkspaceDialog {
    pub(crate) fn is_shown(&self) -> bool {
        self.shown
    }

    pub(crate) fn closed(&mut self, cx: &mut Context<Self>) {
        self.model_picker = None;
        self.shown = false;
        self.links.set_shown(false);
        self.prompt.dictation.update(cx, |field, cx| field.set_enabled(false, cx));
    }

    fn dictation_about(&self, typed: &str, _: &App) -> dictation_ui::About {
        let attached = self.attached.names();
        let chosen_repo = self.offer.projects.iter().find(|(id, _)| id == &self.project).map(|(_, name)| name.as_str());
        let projects = self.offer.projects.iter().map(|(_, name)| name.as_str()).collect();
        let field = Field::NewWorkspace { typed, attached: &attached, chosen_repo, repos: projects };
        dictation_ui::About::new(dictation_ui::Within::default(), field.picked())
    }

    pub(crate) fn new(
        project: ProjectId,
        offer: Offer,
        keeping: Keeping,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let changed = |this: &mut Self, _: &_, event: &InputEvent, _: &mut Window, cx: &mut Context<Self>| match event {
            InputEvent::PressEnter { shift: false, .. } => this.create(cx),
            InputEvent::Change => {
                this.keep(false, cx);
                cx.notify();
            }
            InputEvent::PressEnter { shift: true, .. } | InputEvent::Focus | InputEvent::Blur => {}
        };
        let on_event =
            |this: &mut Self, event: &dictation_ui::Event, _: &mut Window, cx: &mut Context<Self>| match event {
                dictation_ui::Event::Ended { submit: true } => this.create(cx),
                dictation_ui::Event::Ended { submit: false } | dictation_ui::Event::Started => {}
                dictation_ui::Event::Error(message) => cx.emit(DialogEvent::Error(message.clone())),
            };
        let options = MessageOptions::new(dictation_ui::Place::NewWorkspace, "What do you want to work on?", 1..=16);
        let prompt = MessageEditor::new(options, Self::dictation_about, on_event, changed, window, cx);
        let links = Links::for_editor(cx);
        let readiness = crate::dictating::observe(cx, |_, cx| cx.notify());
        // The kit gives a dialog the focus when what had it stops being drawn, as the microphone does once dictation
        // starts or its card goes, and the prompt takes it from there, so typing and Escape still reach it. This runs
        // after the kit's listener, since the dialog is made after the window's root. Where the kit leaves focus on
        // nothing, as while a dialog closes, so is it left here.
        let refocus = cx.on_focus_lost(window, |this, window, cx| {
            if this.shown && window.focused(cx).is_some() {
                this.prompt.input.update(cx, |prompt, cx| prompt.focus(window, cx));
            }
        });
        let model_lookup = client_ui::FollowedModels::new(keeping.hub(), cx);
        let providers = SubscriptionHandle::new(keeping.hub().client::<ProvidersClient>().configurations(), cx);
        let (model, effort, mode, attached) = (None, None, None, Attachments::default());
        Self {
            project,
            section: None,
            repository: None,
            provider: None,
            offer,
            prompt,
            model_picker: None,
            model_lookup,
            providers,
            links,
            shown: false,
            chosen_agent: None,
            level_id: None,
            speed: None,
            model,
            effort,
            mode,
            attached,
            keeping,
            _subscriptions: vec![readiness, refocus],
        }
    }

    pub(crate) fn set_offer(&mut self, offer: Offer, cx: &mut Context<Self>) {
        self.bring_back_on_a_new_round(cx);
        if let Some(records) = self.keeping.hub().records() {
            self.links.follow_records(records);
            self.links.records_changed(&offer.models.0, cx);
        }
        if offer != self.offer {
            self.offer = offer;
            cx.notify();
        }
    }

    pub(crate) fn set_project(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        if project != self.project {
            self.model_picker = None;
            self.project = project;
            self.repository = None;
            self.provider = None;
            self.drop_unavailable_choice();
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
        self.keep(true, cx);
        cx.notify();
    }

    /// The project's own provider is kept as none chosen, so the workspace goes on following the project's.
    pub(super) fn choose_provider(&mut self, provider: Option<ProviderName>, cx: &mut Context<Self>) {
        self.model_picker = None;
        self.provider = provider;
        self.drop_unavailable_choice();
        self.keep(true, cx);
        cx.notify();
    }

    fn drop_unavailable_choice(&mut self) {
        if self
            .chosen_agent
            .is_some_and(|agent| !self.model_lookup.is_agent_available(agent, &self.effective_provider()))
        {
            self.chosen_agent = None;
            self.model = None;
            self.effort = None;
            self.level_id = None;
            self.speed = None;
            self.plan(self.planning());
        }
    }

    pub(super) fn create(&mut self, cx: &mut Context<Self>) {
        if self.can_create() {
            // Creating without a first prompt is valid too, so even an empty recording must finish this action.
            if self.prompt.dictation.update(cx, |field, cx| field.finish_before_submit(true, cx)) {
                return;
            }
            cx.emit(DialogEvent::Create);
        }
    }

    pub(super) fn can_create(&self) -> bool {
        self.offer.can_create
            && self.has_available_agents()
            && !self.models_waiting()
            && (!self.needs_selection_check() || self.selection_available())
    }

    /// The hub keeps the submitted draft until the first chat has it. The dialog can start another immediately.
    pub(crate) fn take_request(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Request {
        self.capture_selection();
        self.keep(true, cx);
        let made_of = self.to_keep(cx);
        let text = self.prompt.text(cx);
        self.prompt.dictation.update(cx, |field, cx| field.sent(dictation_ui::Within::default(), text.clone(), cx));
        self.prompt.clear(window, cx);
        self.clear_model();
        self.mode = None;
        let files = self.attached.take();
        let coming_back = self.stop_bringing_back();
        cx.notify();
        let prompt = Prompt::carrying(text, files);
        Request { project: self.project.clone(), section: self.section.clone(), prompt, coming_back, made_of }
    }

    /// Put the prompt before anything typed since. A newer model choice wins.
    pub(crate) fn give_back(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        let Request { prompt, coming_back, made_of, .. } = request;
        let Prompt { text, files, .. } = prompt;
        if self.untouched() {
            self.chosen_agent = made_of.agent;
            self.model = made_of.model;
            self.effort = made_of.effort;
            self.level_id = made_of.level_id;
            self.speed = made_of.speed;
        }
        if made_of.mode.is_some_and(|mode| mode.plan) {
            self.plan(true);
        }
        for problem in self.attached.put_back(files) {
            cx.emit(DialogEvent::Error(problem));
        }
        self.bring_back_too(coming_back, cx);
        if !text.is_empty() {
            let text = joined(text, &self.prompt.text(cx));
            self.prompt.restore_at_end(text, window, cx);
        }
        self.keep(true, cx);
        cx.notify();
    }

    pub(super) fn attach(reading: attached::Reading, cx: &mut Context<Self>) {
        attached::read_into(reading, cx, |t| &mut t.attached, Self::attached);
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
        self.prompt.input.focus_handle(cx)
    }
}

#[cfg(any(test, feature = "testing"))]
impl NewWorkspaceDialog {
    pub fn project(&self) -> &ProjectId {
        &self.project
    }

    pub fn prompt_text(&self, cx: &App) -> String {
        self.prompt.text(cx)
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
}
