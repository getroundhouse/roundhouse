//! The AWS role a person chooses for a project: saving it, telling its workspaces' workers of it, and signing the
//! tokens they exchange with AWS for its credentials. `docs/decisions/aws-trusts-the-hub.md` says why.

use std::sync::Arc;

use hub_public::{ForAws, Issuer, NotIssued};
use protocol::client::aws::SaveAwsRole;
use protocol::client::machines::{SaveFailure, SaveResult};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{AwsRole, ProjectId, ProviderName, WorkspaceId};
use protocol::worker::aws::SignedForAws;
use tokio::sync::watch;
use tracing::info;

use super::workspace_scripts::PROJECT_CHANGED;
use super::{Edit, Hub, off_thread};
use crate::error::internal;
use crate::store::Store;

const NOT_A_ROLE: &str = "That isn’t a role’s ARN. One looks like arn:aws:iam::123456789012:role/NAME.";

#[derive(Default)]
pub(super) struct Aws {
    /// `None` on a hub that signs nothing, such as one in memory.
    pub(super) issuer: Option<Arc<Issuer>>,
    /// Told after any project's role is saved.
    changes: watch::Sender<()>,
}

/// The role of a workspace's project as it was last read, for its worker's link to follow.
pub(crate) struct ProjectsAwsRole {
    store: Arc<Store>,
    project: ProjectId,
    changes: watch::Receiver<()>,
    role: Option<AwsRole>,
}

impl ProjectsAwsRole {
    pub(crate) fn role(&self) -> Option<&AwsRole> {
        self.role.as_ref()
    }

    /// `false` once the hub has gone. One that can't be read stays as it was until the next change.
    pub(crate) async fn until_changed(&mut self) -> bool {
        while self.changes.changed().await.is_ok() {
            if let Ok(role) = read(self.store.clone(), self.project.clone()).await
                && role != self.role
            {
                self.role = role;
                return true;
            }
        }
        false
    }
}

async fn read(store: Arc<Store>, project: ProjectId) -> Result<Option<AwsRole>, ApiError> {
    off_thread(move || store.aws_role(&project)).await
}

impl Edit<'_> {
    pub(crate) async fn save_aws_role(&self, request: SaveAwsRole) -> rrpc::Result<SaveResult> {
        if request.role.as_ref().is_some_and(|role| !role.arn.contains(":role/")) {
            return Ok(Err(SaveFailure::Invalid(NOT_A_ROLE.into())));
        }
        let Some(project) = self.write(move |tx| Store::save_aws_role(tx, &request)).await? else {
            return Ok(Err(SaveFailure::Conflict(PROJECT_CHANGED.into())));
        };
        self.hub.aws.changes.send_replace(());
        self.hub.notify(HubNotice::Project(project));
        Ok(Ok(()))
    }
}

impl Hub {
    /// `None` on Local, which keeps its machine's AWS login whatever the project's role.
    pub(crate) async fn projects_aws_role(
        &self,
        provider: &ProviderName,
        project: &ProjectId,
    ) -> Result<Option<ProjectsAwsRole>, ApiError> {
        if provider.is_local() {
            return Ok(None);
        }
        // Before it's read, so no change is missed.
        let changes = self.aws.changes.subscribe();
        let (store, project) = (self.store.clone(), project.clone());
        let role = read(store.clone(), project.clone()).await?;
        Ok(Some(ProjectsAwsRole { store, project, changes, role }))
    }

    /// Whoever ran the tool that needed it is told why there's none.
    pub(super) async fn sign_for_aws(&self, id: &WorkspaceId) -> Result<SignedForAws, ApiError> {
        let workspace = self.workspace(id).await?;
        let project = workspace.project_id;
        if workspace.provider.is_local() {
            return Err(unavailable("Workspaces on Local use this machine’s AWS login."));
        }
        let role = read(self.store.clone(), project.clone()).await?;
        let role = role.ok_or_else(|| unavailable("This project has no AWS role."))?;
        let on = *self.public_address.setting().borrow();
        let issuer = self.aws.issuer.clone().filter(|_| on).ok_or_else(|| {
            unavailable("The hub’s public address is off, and AWS needs it. Turn it on in Settings → Roundhouse Link.")
        })?;
        let (workspace, arn, of) = (id.clone(), role.arn.clone(), project.clone());
        let signed = off_thread(move || {
            let asked = ForAws { project: &of, workspace: &workspace, role: &arn };
            issuer.token_for_aws(&asked).map_err(|error| unsigned(&error))
        });
        let token = signed.await?;
        info!(name: "aws.token_signed", workspace_id = %id, project_id = %project, "Signed a token for AWS");
        Ok(SignedForAws { token, role })
    }
}

fn unavailable(why: &str) -> ApiError {
    ApiError::new(ErrorCode::Unavailable, why)
}

fn unsigned(error: &NotIssued) -> ApiError {
    match error {
        NotIssued::NoAddress => unavailable("The hub’s public address isn’t ready yet. Try again in a minute."),
        NotIssued::Kept(_) | NotIssued::Name(_) | NotIssued::Key(_) | NotIssued::Json(_) => {
            internal(format!("signing a token for AWS: {error}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::prelude::BASE64_URL_SAFE_NO_PAD;
    use connection_iroh::RelayMode;
    use hub_public::PublicAddress;
    use protocol::model::{Workspace, WorkspaceStatus};
    use protocol::worker::AwsSet;
    use protocol::worker::aws::WorkloadIdentityClient;

    use super::*;
    use crate::hub::stand_in_workers::{Asked, hub_set_up_with_stand_in_workers, hub_with_stand_in_workers};
    use crate::hub::tests::{aws_role, save_aws_role};
    use crate::hub::workspaces::WorkspaceToMake;

    async fn a_workspace_on(hub: &Arc<Hub>, provider: &str) -> Workspace {
        let request = WorkspaceToMake {
            workspace_id: None,
            project_id: "r".into(),
            section: None,
            repository_id: None,
            name: None,
            base_ref: None,
            client_request_id: None,
            provider: Some(provider.into()),
        };
        hub.make_workspace_on(request, None).await.unwrap()
    }

    async fn signs(asked: &Asked, workspace: &Workspace) -> Result<SignedForAws, ApiError> {
        let hub = asked.worker(&workspace.id).hub().unwrap();
        WorkloadIdentityClient::new(hub).sign_for_aws().await.unwrap()
    }

    #[tokio::test]
    async fn a_projects_workspaces_off_local_are_sent_its_role_as_their_workers_start_and_as_it_changes() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        asked.offer_second(&hub);
        let before = hub.store.get_project(&"r".into()).unwrap().rev;
        save_aws_role(&hub, "r", None, Some(aws_role("Deploy"))).await.unwrap();
        let stale = save_aws_role(&hub, "r", Some(before), None).await;
        assert!(matches!(stale, Err(SaveFailure::Conflict(_))), "{stale:?}");
        let mistyped = save_aws_role(&hub, "r", None, Some(AwsRole { arn: "Deploy".into(), ..aws_role("") })).await;
        assert_eq!(mistyped, Err(SaveFailure::Invalid(NOT_A_ROLE.into())));

        let (local, elsewhere) = (a_workspace_on(&hub, "local").await, a_workspace_on(&hub, "second").await);

        let sent = |workspace: &Workspace| asked.worker(&workspace.id).asked::<AwsSet>();
        assert_eq!(sent(&elsewhere), [AwsSet { role: Some(aws_role("Deploy")) }]);
        save_aws_role(&hub, "r", None, None).await.unwrap();
        waiting::task::until(waiting::LIMIT, "the change to be sent", || sent(&elsewhere).len() == 2).await;
        assert_eq!(sent(&elsewhere)[1], AwsSet { role: None });
        assert_eq!(sent(&local), []);
    }

    #[tokio::test]
    async fn a_token_is_signed_for_the_workspaces_project_and_role_only_once_everything_it_needs_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_set_up_with_stand_in_workers(dir.path(), |hub| {
            hub.public_address = Arc::new(PublicAddress::new(Some(RelayMode::Disabled)));
            hub.aws.issuer = Some(Arc::new(Issuer::in_dir(dir.path())));
        });
        asked.offer_second(&hub);
        let workspace = a_workspace_on(&hub, "second").await;
        let why = async || {
            let refused = signs(&asked, &workspace).await.unwrap_err();
            assert_eq!(refused.code, ErrorCode::Unavailable);
            refused.message
        };

        assert_eq!(why().await, "This project has no AWS role.");
        save_aws_role(&hub, "r", None, Some(aws_role("Deploy"))).await.unwrap();
        let off = why().await;
        assert!(off.contains("public address is off"), "{off}");
        hub.public_address.turn(true);
        let unready = why().await;
        assert!(unready.contains("isn’t ready"), "{unready}");
        hub_public::keep_a_name(dir.path()).unwrap();
        // As while its archive script runs.
        let archiving =
            Workspace { status: WorkspaceStatus::Archiving, ..hub.store.get_workspace(&workspace.id).unwrap() };
        hub.store.seed_update_workspace(&archiving).unwrap();
        let SignedForAws { token, role } = signs(&asked, &workspace).await.unwrap();

        let claims = token.as_str().split('.').nth(1).unwrap();
        let claims: serde_json::Value =
            serde_json::from_slice(&BASE64_URL_SAFE_NO_PAD.decode(claims).unwrap()).unwrap();
        assert_eq!(role, aws_role("Deploy"));
        assert_eq!(claims["sub"], "project:r");
        assert_eq!(claims["workspace_id"], workspace.id.as_str());
        assert_eq!(claims["https://aws.amazon.com/roles"], serde_json::json!([role.arn]));
    }

    #[tokio::test]
    async fn local_is_signed_nothing_whatever_its_projects_role() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        save_aws_role(&hub, "r", None, Some(aws_role("Deploy"))).await.unwrap();
        let workspace = a_workspace_on(&hub, "local").await;

        let refused = signs(&asked, &workspace).await.unwrap_err();

        assert_eq!(refused.message, "Workspaces on Local use this machine’s AWS login.");
    }
}
