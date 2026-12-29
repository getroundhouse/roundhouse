//! Changes an agent asks for to its project's settings, or to the hub's.
//! `docs/decisions/agents-ask-to-change-hub-settings.md` says what each setting has in common.

use std::sync::Arc;
use std::time::Duration;

use protocol::capability::approvals::SettingsChange;
use protocol::client::aws::SaveAwsRole;
use protocol::client::switches::Switch;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ApprovalId, AwsRole, ProjectId, ProviderName, Session};
use protocol::worker::REVIEW_WITHIN;
use ring::digest::{SHA256, digest};
use serde::Serialize;
use tokio::time::Instant;

use super::super::Hub;
use super::super::aws::NOT_A_ROLE;
use super::super::workspace_scripts::validate_script;
use crate::scheduling::RunCaller;

#[derive(serde::Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ConfigureProject {
    revision: String,
    reason: String,
    image: Option<ImageScript>,
    aws: Option<AwsRole>,
}

#[derive(serde::Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImageScript {
    provider: ProviderName,
    script: String,
}

#[derive(serde::Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ConfigureHub {
    revision: String,
    reason: String,
    public_address: Option<bool>,
}

/// How long after [`REVIEW_WITHIN`] the hub still answers, before the worker gives up on it.
const ANSWERS_WITHIN: Duration = Duration::from_secs(45);

/// Who's asking for a change, the revision of the setting they read, and why they want it.
struct Asking<'a> {
    session: &'a Session,
    caller: RunCaller,
    revision: String,
    reason: String,
}

/// What an agent gives back to change a setting, so that it can only replace the value it read.
pub(super) fn revision_of(saved: &impl Serialize) -> String {
    let value = serde_json::to_vec(saved).unwrap_or_default();
    let first = digest(&SHA256, &value).as_ref().first_chunk().copied().unwrap_or_default();
    format!("{:016x}", u64::from_be_bytes(first))
}

/// The revision of the value it replaces.
fn read_at(change: &SettingsChange) -> String {
    match change {
        SettingsChange::Image { before, .. } => revision_of(before),
        SettingsChange::Aws { before, .. } => revision_of(before),
        SettingsChange::PublicAddress { .. } => revision_of(&false),
    }
}

impl Hub {
    pub(super) async fn configure_project(
        self: &Arc<Self>,
        session: &Session,
        caller: RunCaller,
        asked: ConfigureProject,
    ) -> Result<(), ApiError> {
        let ConfigureProject { revision, reason, image, aws } = asked;
        let id = self.workspace(&session.workspace_id).await?.project_id;
        let change = match (image, aws) {
            (Some(image), None) => self.image_change(&id, image).await?,
            (None, Some(role)) => self.role_change(&id, role).await?,
            (Some(_), Some(_)) | (None, None) => return Err(one_setting()),
        };
        self.change_setting(&id, Asking { session, caller, revision, reason }, change).await
    }

    pub(super) async fn configure_hub(
        self: &Arc<Self>,
        session: &Session,
        caller: RunCaller,
        asked: ConfigureHub,
    ) -> Result<(), ApiError> {
        let ConfigureHub { revision, reason, public_address } = asked;
        let id = self.workspace(&session.workspace_id).await?.project_id;
        let change = self.address_change(public_address.ok_or_else(one_setting)?).await?;
        self.change_setting(&id, Asking { session, caller, revision, reason }, change).await
    }

    /// Returns once the change has taken effect. `None` is for a setting that already has the value asked for.
    async fn change_setting(
        self: &Arc<Self>,
        project: &ProjectId,
        asking: Asking<'_>,
        change: Option<SettingsChange>,
    ) -> Result<(), ApiError> {
        let Asking { session, caller, revision, reason } = asking;
        let Some(change) = change else { return Ok(()) };
        if revision != read_at(&change) {
            return Err(changed());
        }
        if reason.trim().is_empty() || reason.len() > 2048 {
            return Err(invalid("Give a reason of up to 2048 bytes."));
        }
        let answer_by = Instant::now() + REVIEW_WITHIN + ANSWERS_WITHIN;
        let id = ApprovalId::for_settings_change(&super::super::new_id());
        self.scheduled_session(&session.id).await?.approve_change(caller, id, change.asked(reason)).await?;
        if self.make(project.clone(), change, answer_by).await? { Ok(()) } else { Err(changed()) }
    }

    /// Saves it, unless the setting isn't what the person was shown any more, and waits for it to take effect.
    async fn make(
        self: &Arc<Self>,
        project: ProjectId,
        change: SettingsChange,
        answer_by: Instant,
    ) -> Result<bool, ApiError> {
        match change {
            SettingsChange::Image { provider_id, before, after, .. } => {
                self.save_approved_image_script(project, provider_id, (before, after)).await
            }
            SettingsChange::Aws { before, after, .. } => {
                let save = SaveAwsRole { project, expected: before, role: Some(after) };
                Ok(self.save_approved_aws_role(save).await?.is_ok())
            }
            SettingsChange::PublicAddress { .. } => {
                let saved = self.turn_approved_switch(Switch::PublicAddress, true).await?;
                if saved {
                    self.address_settles(answer_by).await;
                }
                Ok(saved)
            }
        }
    }

    async fn image_change(&self, id: &ProjectId, asked: ImageScript) -> Result<Option<SettingsChange>, ApiError> {
        let ImageScript { provider, script } = asked;
        if !self.providers_of_images(id).contains(&provider) {
            return Err(invalid("That provider doesn't offer base images."));
        }
        validate_script(&script).map_err(invalid)?;
        let before = self.machine_settings(id, &provider).await?.image;
        if before == script {
            return Ok(None);
        }
        // A person shouldn't be asked for what can't be done yet.
        drop(self.no_image_builds(id, &provider)?);
        Ok(Some(SettingsChange::Image {
            project: self.project_name(id).await?,
            provider: self.providers().settings(&provider).label.unwrap_or_else(|| provider.to_string()),
            current: self.current_base_image(id, &provider).await?.is_some(),
            provider_id: provider,
            before,
            after: script,
        }))
    }

    async fn role_change(&self, id: &ProjectId, role: AwsRole) -> Result<Option<SettingsChange>, ApiError> {
        if !role.is_written_as_one() {
            return Err(invalid(NOT_A_ROLE));
        }
        let read = id.clone();
        let before = self.blocking(move |store| store.aws_role(&read)).await?;
        if before.as_ref() == Some(&role) {
            return Ok(None);
        }
        let (hub, project) = (self.machine_name.read().await, self.project_name(id).await?);
        Ok(Some(SettingsChange::Aws { hub, project, before, after: role }))
    }

    async fn address_change(&self, on: bool) -> Result<Option<SettingsChange>, ApiError> {
        if !on {
            return Err(invalid("Only a person can turn the public address off."));
        }
        if !self.public_address.can_be_on() {
            return Err(invalid(super::public_address::UNAVAILABLE));
        }
        if *self.public_address.setting().borrow() {
            return Ok(None);
        }
        Ok(Some(SettingsChange::PublicAddress { hub: self.machine_name.read().await }))
    }

    async fn project_name(&self, id: &ProjectId) -> Result<String, ApiError> {
        let id = id.clone();
        Ok(self.blocking(move |store| store.get_project(&id)).await?.name)
    }
}

fn one_setting() -> ApiError {
    invalid("Give one setting in each call.")
}

fn changed() -> ApiError {
    let why = "The setting has changed since you read it, so nothing was saved. Read it again first.";
    ApiError::new(ErrorCode::Conflict, why)
}

fn invalid(why: &str) -> ApiError {
    ApiError::new(ErrorCode::InvalidRequest, why)
}
