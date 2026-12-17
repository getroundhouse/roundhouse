use serde::{Deserialize, Serialize};

use super::super::{AgentKind, ModelName};
use super::Refusal;
use crate::capability::Capabilities;
use crate::capability::approvals::{ApprovalMode, ModeChoice};
use crate::capability::settings::{Effort, EffortOffer, ModelCatalog, ModelOffer, Models, Settings};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RunCapabilities {
    pub run: super::super::RunId,
    pub claims: Box<crate::capability::Capabilities>,
}

impl RunCapabilities {
    pub fn new(run: super::super::RunId, claims: crate::capability::Capabilities) -> Self {
        Self { run, claims: Box::new(claims) }
    }
}

/// A local worker resolves System on its own PATH each time. A hub cannot supply a program path.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CliSource {
    #[default]
    Managed,
    System,
    #[serde(other)]
    Unknown,
}

impl CliSource {
    pub fn is_managed(&self) -> bool {
        *self == Self::Managed
    }
}

/// The hub serves one for each kind it runs, so a client offers what the agent takes rather than holding its own
/// list.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AgentDescription {
    #[n(1)]
    pub kind: AgentKind,
    /// What the kind's runs can do, unless a run says otherwise as it launches.
    #[n(2)]
    pub capabilities: Capabilities,
    /// The name at the head of a turn’s card, such as "Claude Code".
    #[n(3)]
    pub name: String,
    /// What the heading over the limits of the account it runs under says, such as "Claude usage".
    #[n(4)]
    pub usage_heading: String,
    /// The release supplied by this hub for new managed installations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub managed_version: Option<String>,
    /// A browser sign-in is separate so an older client never asks the person to paste a token for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(6)]
    pub sign_in: Option<AgentSignIn>,
    /// Instructions for making a token to paste into Agents. The hub refuses `account_connect` for other logins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(7)]
    pub login: Option<LoginDescription>,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentSignIn {
    #[n(1)]
    ChatGpt,
    #[serde(other)]
    #[n(2)]
    Unknown,
}

impl AgentDescription {
    pub fn accepts_login(&self) -> bool {
        self.login.is_some() || self.sign_in == Some(AgentSignIn::ChatGpt)
    }
}

/// How to make a long-lived token with the agent’s CLI.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LoginDescription {
    /// The command the person runs to make the token, as they'd type it, such as `claude setup-token`.
    #[n(1)]
    pub made_with: String,
    /// If the CLI says. [`HeldLogin::ends_at_ms`] is worked out from it, since the CLI doesn't say when a given token
    /// ends.
    ///
    /// [`HeldLogin::ends_at_ms`]: super::super::HeldLogin::ends_at_ms
    #[serde(default)]
    #[n(2)]
    pub lasts_ms: Option<i64>,
}

#[derive(thiserror::Error, Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotOffered {
    #[error("the agent isn't offered that effort")]
    Effort,
    #[error("the agent isn't offered that approval mode, so a chat can't have it")]
    Mode,
    #[error("the agent does not offer those settings")]
    Settings,
}

impl AgentDescription {
    pub fn discovers_models(&self) -> bool {
        matches!(self.capabilities.settings.models, Some(Models::Discoverable { .. }))
    }

    /// None for a kind that discovers its models, until [`AgentDescription::with_catalog`]. A chat can run another,
    /// such as one named by its full ID.
    pub fn models(&self) -> &[ModelOffer] {
        self.capabilities.settings.models.as_ref().map_or(&[], Models::offered)
    }

    #[must_use]
    pub fn with_catalog(mut self, catalog: ModelCatalog) -> Self {
        self.capabilities.settings.models = Some(Models::Static(catalog));
        self
    }

    /// What the hub gives a chat that names none. Only the mode, for a kind that discovers its models, until
    /// [`AgentDescription::with_catalog`] says them.
    pub fn defaults(&self) -> Settings {
        let catalog = self.capabilities.settings.models.as_ref().and_then(Models::catalog);
        let model = catalog.and_then(ModelCatalog::initial).map(|offer| offer.model.clone());
        let effort = model.as_ref().map(|model| self.effort_for_choice(model, None));
        Settings { model, mode: self.default_mode(), effort, ..Settings::default() }
    }

    /// Least first. For a model that isn't offered, every level an offered one takes, since what it takes is the
    /// agent's CLI's to say.
    pub fn efforts_for(&self, model: &ModelName) -> Vec<Effort> {
        self.effort_offers(model).into_iter().map(|e| e.id().clone()).collect()
    }

    pub fn effort_offers(&self, model: &ModelName) -> Vec<EffortOffer> {
        if let Some(offer) = self.offer(model) {
            return offer.efforts.clone();
        }
        let mut every: Vec<EffortOffer> = Vec::new();
        for level in self.models().iter().flat_map(|offer| &offer.efforts) {
            if level.id().known().is_some() && !every.iter().any(|seen| seen.id() == level.id()) {
                every.push(EffortOffer::Id(level.id().clone()));
            }
        }
        every
    }

    pub fn offers_effort(&self, model: &ModelName, effort: &Effort) -> bool {
        let levels = self.efforts_for(model);
        if levels.is_empty() { effort == &Effort::Unset } else { effort.as_str().is_some() && levels.contains(effort) }
    }

    /// For a model that isn't offered, the default is that of the one a chat starts on.
    pub fn effort_for_choice(&self, model: &ModelName, previous: Option<&Effort>) -> Effort {
        let levels = self.efforts_for(model);
        let starts_on = || {
            let catalog = self.capabilities.settings.models.as_ref().and_then(Models::catalog)?;
            catalog.initial()
        };
        let offer = self.offer(model).or_else(starts_on);
        let default = offer.and_then(|offer| offer.default_effort.as_ref());
        previous
            .filter(|e| levels.contains(e))
            .or_else(|| default.filter(|e| levels.contains(e)))
            .or_else(|| levels.first())
            .cloned()
            .unwrap_or(Effort::Unset)
    }

    pub fn compacts(&self) -> bool {
        self.capabilities.context.compaction.is_some()
    }

    pub fn label(&self, model: &ModelName) -> Option<&str> {
        self.offer(model).map(|offer| offer.label.as_str())
    }

    fn offer(&self, model: &ModelName) -> Option<&ModelOffer> {
        self.models().iter().find(|offer| offer.model == *model)
    }

    /// The one a chat starts in first.
    pub fn modes(&self) -> Vec<ApprovalMode> {
        let modes = self.capabilities.approvals.modes.as_ref();
        modes.map_or_else(Vec::new, |modes| [modes.default].into_iter().chain(modes.others.iter().copied()).collect())
    }

    pub fn default_mode(&self) -> Option<ApprovalMode> {
        self.modes().first().copied()
    }

    pub fn plan_mode(&self) -> Option<ApprovalMode> {
        self.modes().into_iter().find(|mode| mode.plan)
    }

    pub fn mode_for(&self, planning: bool) -> Option<ApprovalMode> {
        if planning { self.plan_mode() } else { self.default_mode() }
    }

    /// What a chat runs on, given the model, effort and mode an agent asked for, as `start_workspace`, `start_chat` and
    /// `change_chat` will take them (#3672). Each left out is what [`AgentDescription::defaults`] gives, and an effort
    /// left out is the default of the model asked for. Only a model offered is taken, as in the new-workspace dialog.
    pub fn settings_for(
        &self,
        model: Option<ModelName>,
        effort: Option<Effort>,
        mode: Option<ModeChoice>,
    ) -> Result<Settings, Refusal> {
        if self.discovers_models() {
            return Err(Refusal::ModelsUnread { agent: self.kind, why: None });
        }
        let defaults = self.defaults();
        let model = match model {
            Some(asked) if self.offer(&asked).is_none() => {
                let offered = self.models().iter().map(|offer| offer.model.clone()).collect();
                return Err(Refusal::Model { agent: self.kind, asked, offered, default: defaults.model });
            }
            asked => asked.or(defaults.model),
        };
        let effort = match (&model, effort) {
            (Some(model), Some(asked)) if !self.offers_effort(model, &asked) => {
                return Err(self.effort_refused(model.clone(), asked));
            }
            (Some(model), None) => Some(self.effort_for_choice(model, None)),
            (_, asked) => asked,
        };
        let mode = match mode {
            Some(asked) => Some(asked.among(self).ok_or_else(|| self.mode_refused(asked))?),
            None => defaults.mode,
        };
        Ok(Settings { model, mode, effort, ..Settings::default() })
    }

    fn effort_refused(&self, model: ModelName, asked: Effort) -> Refusal {
        let takes = self.efforts_for(&model);
        if takes.is_empty() {
            return Refusal::NoEffort { model };
        }
        Refusal::Effort { default: self.effort_for_choice(&model, None), model, asked, takes }
    }

    /// It says to leave mode out for the choice that gives the mode a chat starts in, where one does.
    fn mode_refused(&self, asked: ModeChoice) -> Refusal {
        let default = self.default_mode().and_then(|starts_in| ModeChoice::of(starts_in, self));
        Refusal::Mode { agent: self.kind, asked, default }
    }

    /// Never a mode or an effort this build has no name for, since neither could be passed on to the agent. Any model
    /// is taken, since the agent's CLI takes full IDs as well as the names offered, and says itself which it doesn't
    /// know.
    pub fn takes(&self, settings: &Settings) -> Result<(), NotOffered> {
        if settings.mode.is_some_and(|mode| !mode.is_known() || !self.modes().contains(&mode)) {
            return Err(NotOffered::Mode);
        }
        if let Some(effort) = &settings.effort
            && !self.discovers_models()
        {
            let allowed = match &settings.model {
                Some(model) => self.offers_effort(model, effort),
                None => {
                    effort.as_str().is_some()
                        && self.models().iter().any(|offer| offer.efforts.iter().any(|e| e.id() == effort))
                }
            };
            if !allowed {
                return Err(NotOffered::Effort);
            }
        }
        if !settings.allowed(&self.capabilities) {
            return Err(NotOffered::Settings);
        }
        Ok(())
    }
}
