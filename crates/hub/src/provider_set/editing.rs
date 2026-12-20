//! Prepare changes to the hub's live providers before committing the matching database edit.
use std::sync::Arc;

use protocol::client::machines::{ChangeProvider, ProviderChange};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Project, ProjectId, ProviderName, ProviderSettings};
use providers::Provider;

use super::configuration::{Entry, ProviderSet};

pub(super) fn invalid(message: &str) -> ApiError {
    ApiError::new(ErrorCode::InvalidRequest, message)
}

impl ProviderSet {
    pub(crate) fn settings(&self, name: &ProviderName) -> ProviderSettings {
        self.profiles.get(name).cloned().unwrap_or_default()
    }

    pub(crate) fn available(&self, name: &ProviderName, project: &ProjectId) -> bool {
        self.profiles.get(name).is_none_or(|profile| profile.available_to(project))
    }

    /// The one `chosen`, or otherwise the project's. A name chosen that the project can't use is refused with the
    /// names it can, so an agent that asked for one can ask again.
    pub(crate) fn for_project<'a>(
        &'a self,
        project: &'a Project,
        chosen: Option<&'a ProviderName>,
    ) -> Result<(&'a ProviderName, Arc<dyn Provider>), ApiError> {
        if let Some(name) = chosen
            && (self.get(name).is_none() || !self.available(name, &project.id))
        {
            let usable = self.configured().map(|(name, ..)| name).filter(|name| self.available(name, &project.id));
            let mut usable = usable.map(ProviderName::as_str).collect::<Vec<_>>();
            usable.sort_unstable();
            let usable = usable.join(", ");
            return Err(invalid(&format!("This project can’t use a provider named {name}. It can use {usable}.")));
        }
        let (name, provider) = match chosen.or_else(|| project.preferred_provider()) {
            Some(name) => (
                name,
                self.get(name).ok_or_else(|| {
                    ApiError::new(ErrorCode::Unavailable, format!("Provider {name} is no longer available."))
                })?,
            ),
            None => self.for_new_workspace()?,
        };
        if !self.available(name, &project.id) {
            return Err(invalid("This project can’t use that provider."));
        }
        Ok((name, provider))
    }

    pub(crate) fn editable(&self) -> bool {
        self.stand_in.is_some() || self.source.is_some()
    }

    pub(crate) fn edited(&self, change: &ChangeProvider) -> Result<Self, ApiError> {
        let mut next = self.clone();
        if !self.editable() {
            return Err(invalid("The hub can’t edit this provider configuration."));
        }
        let name = &change.name;
        match &change.change {
            ProviderChange::AddMicrosandbox { settings } => {
                if next.get(name).is_some() || name.is_local() {
                    return Err(invalid("That provider already exists."));
                }
                let entry = Entry::microsandbox(name.clone());
                if let Some(source) = &self.source {
                    let program = entry.made(source).ok_or_else(|| invalid("Couldn’t configure Microsandbox."))?;
                    next.add(name.clone(), Arc::new(program));
                } else if let Some(create) = &self.stand_in {
                    next.by_name.insert(name.clone(), create(name.as_str()));
                }
                next.kinds.insert(name.clone(), "microsandbox".into());
                next.profiles.insert(name.clone(), settings.clone());
            }
            ProviderChange::Save { settings } => {
                next.profiles.insert(name.clone(), settings.clone());
            }
            ProviderChange::MakeDefault => {
                next.default = Ok(name.clone());
            }
            ProviderChange::Remove => {
                next.by_name.remove(name);
                next.programs.retain(|p| p.name() != name.as_str());
                next.kinds.remove(name);
                next.profiles.remove(name);
            }
            ProviderChange::Test | ProviderChange::Unknown => return Err(invalid("Unknown provider change.")),
        }
        Ok(next)
    }
}
