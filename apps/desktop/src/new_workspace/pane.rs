use client_core::hints::Field;
use client_core::records::Snapshot;
use client_core::{Agents, FilesFor};
use client_ui::references::Links;
use client_ui::{MessageEditor, MessageOptions, SubscriptionHandle, plan_mode};
use gpui_kit::component::input::InputEvent;
use gpui_kit::{App, Context, EventEmitter, FocusHandle, Focusable, Hsla, Subscription, Window};
use keeping::Keeping;
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Effort;
use protocol::client::providers::ProvidersClient;
use protocol::model::{AgentDescription, AgentKind, AttachmentId, ModelName, ProjectId, ProviderName, RepositoryId};
use protocol::prompt::Prompt;

use super::{Request, keeping};
use crate::attached;
use crate::attached::{Attachments, joined};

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
pub(crate) enum StartEvent {
    /// Asks to create the workspace, sent only while the app could make one. It takes the request with
    /// [`NewWorkspacePane::take_request`].
    Create {
        empty: bool,
    },
    Dismiss,
    ManageModels(ProviderName, Option<protocol::model_scale::ScaleLevelId>),
    Error(String),
}

pub struct NewWorkspacePane {
    pub(super) model_picker: Option<gpui_kit::Entity<client_ui::model_selection::Picker>>,
    pub(super) model_lookup: client_ui::FollowedModels,
    pub(super) providers: SubscriptionHandle<protocol::client::providers::Configurations>,
    pub(super) project: ProjectId,
    /// Chosen by the button that opened the pane, independent of changes to its draft.
    pub(crate) section: Option<protocol::model::SectionId>,
    pub(super) repository: Option<RepositoryId>,
    /// `None` for wherever the project's workspaces run.
    pub(super) provider: Option<ProviderName>,
    pub(super) offer: Offer,
    pub(super) prompt: MessageEditor,
    pub(super) links: Links<()>,
    pub(super) reading: usize,
    pub(super) after_retry: Option<crate::workspace_pane::Composed>,
    pub(super) opening: Option<super::opening::Opening>,
    pub(super) bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    pub(super) pane: gpui_kit::Bounds<gpui_kit::Pixels>,
    pub(super) failure: Option<String>,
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

impl EventEmitter<StartEvent> for NewWorkspacePane {}

impl NewWorkspacePane {
    pub(crate) fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.links.set_shown(true);
        self.prompt.dictation.update(cx, |field, cx| field.set_enabled(true, cx));
        self.prompt.input.update(cx, |prompt, cx| prompt.focus(window, cx));
    }

    pub(crate) fn closed(&mut self, cx: &mut Context<Self>) {
        self.model_picker = None;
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
                this.failure = None;
                this.keep(false, cx);
                cx.notify();
            }
            InputEvent::PressEnter { shift: true, .. } | InputEvent::Focus | InputEvent::Blur => {}
        };
        let on_event =
            |this: &mut Self, event: &dictation_ui::Event, _: &mut Window, cx: &mut Context<Self>| match event {
                dictation_ui::Event::Ended { submit: true } => this.create(cx),
                dictation_ui::Event::Ended { submit: false } | dictation_ui::Event::Started => {}
                dictation_ui::Event::Error(message) => cx.emit(StartEvent::Error(message.clone())),
            };
        let options = MessageOptions::new(dictation_ui::Place::NewWorkspace, "What do you want to work on?", 1..=12);
        let prompt = MessageEditor::new(options, Self::dictation_about, on_event, changed, window, cx);
        let links = Links::for_editor(cx);
        let readiness = crate::dictating::observe(cx, |_, cx| cx.notify());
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
            reading: 0,
            after_retry: None,
            opening: None,
            bounds: gpui_kit::Bounds::default(),
            pane: gpui_kit::Bounds::default(),
            failure: None,
            chosen_agent: None,
            level_id: None,
            speed: None,
            model,
            effort,
            mode,
            attached,
            keeping,
            _subscriptions: vec![readiness],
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
        let content = self.has_prompt(cx);
        if !self.can_create() || self.prompt.dictation.update(cx, |field, cx| field.finish_before_submit(content, cx)) {
            return;
        }
        if content {
            cx.emit(StartEvent::Create { empty: false });
        }
    }

    pub(super) fn empty(&self, cx: &App) -> bool {
        self.reading == 0
            && self.prompt.text(cx).is_empty()
            && !self.attached.has_items()
            && self.restoring_ids().next().is_none()
            && !self.prompt.dictation.read(cx).is_dictating()
    }

    pub(super) fn has_prompt(&self, cx: &App) -> bool {
        protocol::prompt::says_or_carries(&self.prompt.text(cx), self.attached.len() + self.restoring_ids().count())
    }

    pub(crate) fn ready(&self, empty: bool, cx: &App) -> bool {
        self.can_create() && if empty { self.empty(cx) } else { self.has_prompt(cx) }
    }

    pub(super) fn can_create(&self) -> bool {
        self.opening.is_none()
            && self.reading == 0
            && self.offer.can_create
            && self.has_available_agents()
            && !self.models_waiting()
            && (!self.needs_selection_check() || self.selection_available())
    }

    /// The hub keeps the submitted draft until the first chat has it. The pane can start another immediately.
    pub(crate) fn take_request(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Request {
        self.capture_selection();
        self.keep(true, cx);
        let made_of = self.to_keep(cx);
        let text = self.prompt.text(cx);
        self.prompt.dictation.update(cx, |field, cx| field.sent(dictation_ui::Within::default(), text.clone(), cx));
        self.prompt.clear(window, cx);
        let previews = self.attached.previews();
        let files = self.attached.take();
        self.prompt.input.update(cx, |input, cx| input.set_placeholder("Ask the agent to do something", window, cx));
        let coming_back = self.stop_bringing_back();
        cx.notify();
        let prompt = Prompt::carrying(text, files);
        let creation = client_core::new_workspace_request(made_of, self.section.clone());
        let request = Request { project: self.project.clone(), creation, prompt, coming_back };
        self.begin(&request, previews, window, cx);
        request
    }

    /// Put the prompt before anything typed since. A newer model choice wins.
    pub(crate) fn give_back(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt.input.update(cx, |input, cx| input.set_placeholder("What do you want to work on?", window, cx));
        let Request { prompt, coming_back, creation, .. } = request;
        let made_of = creation.made_of;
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
            cx.emit(StartEvent::Error(problem));
        }
        self.bring_back_too(coming_back, cx);
        if !text.is_empty() {
            let text = joined(text, &self.prompt.text(cx));
            self.prompt.restore_at_end(text, window, cx);
        }
        self.keep(true, cx);
        cx.notify();
    }

    /// Put this after anything typed already, unless it's there from before.
    pub(crate) fn draft(&mut self, prompt: &str, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.prompt.text(cx);
        if !typed.contains(prompt.trim_end()) {
            let text = if typed.trim().is_empty() { prompt.to_owned() } else { joined(typed, prompt) };
            self.prompt.restore_at_end(text, window, cx);
            self.keep(true, cx);
        }
    }

    pub(super) fn attach(&mut self, reading: attached::Reading, cx: &mut Context<Self>) {
        self.reading += 1;
        cx.notify();
        // The read must settle before either send action can capture this draft.
        attached::read_into(reading, cx, |t, read, cx| {
            t.reading -= 1;
            let reserved = t.restoring_ids().count();
            if t.attached.add_files(read, reserved) {
                t.keep(true, cx);
            }
        });
    }

    /// The hub lets go of it once what's kept no longer names it.
    pub(super) fn remove_attached(&mut self, id: &AttachmentId, cx: &mut Context<Self>) {
        if let Some(file) = self.attached.remove(id) {
            self.keep(true, cx);
            if file.kept_for == Some(FilesFor::NewWorkspace) {
                self.let_go_of(std::slice::from_ref(id));
            }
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

    pub(super) fn colors(&self, cx: &App) -> (Hsla, Hsla) {
        plan_mode::colors(self.planning(), look::colors(cx).control_edge, cx)
    }

    pub(super) fn toggle_plan_mode(&mut self, cx: &mut Context<Self>) {
        if self.opening.is_some() {
            return;
        }
        self.plan(!self.planning());
        self.keep(true, cx);
        cx.notify();
    }
}

impl Focusable for NewWorkspacePane {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.prompt.input.focus_handle(cx)
    }
}

#[cfg(any(test, feature = "testing"))]
impl NewWorkspacePane {
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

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
