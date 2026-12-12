//! Building a project's base image again once a workspace made from it finds it old.

use std::sync::Arc;
use std::time::Duration;

use protocol::client::ApiError;
use protocol::model::{CommitId, InstanceId, ProviderName, RepoId, Workspace};
use providers::Provider;
use tracing::warn;

use super::super::Hub;
use crate::store::BaseImage;
use crate::timers::Timers;

/// Whether another image is to be built in place of `image`: one that's old, whatever has changed, and one less old
/// where the project's default branch has moved on from the commit it was built at. `default_tip` is that branch's
/// newest commit, and `None` where whoever asks doesn't know it. Not while a build that failed is recent, so a script
/// that fails isn't run again for every workspace made.
pub(super) fn due(
    image: &BaseImage,
    default_tip: Option<&CommitId>,
    failed_at_ms: Option<i64>,
    now_ms: i64,
    timers: &Timers,
) -> bool {
    let since = |then_ms: i64| Duration::from_millis(u64::try_from(now_ms.saturating_sub(then_ms)).unwrap_or(0));
    if failed_at_ms.is_some_and(|failed| since(failed) < timers.base_image_behind_after) {
        return false;
    }
    let age = since(image.built_at_ms);
    let behind = default_tip.is_some_and(|tip| *tip != image.commit);
    age >= timers.base_image_old_after || (behind && age >= timers.base_image_behind_after)
}

impl Hub {
    /// Has another image built for the workspace's project on its provider where `copied`, the image the workspace
    /// was just made a copy of, is due one. On a task apart, so the workspace doesn't wait. `default_tip` is the
    /// newest commit of the project's default branch, where the workspace started there.
    pub(in super::super) async fn renew_base_image(
        self: &Arc<Self>,
        workspace: &Workspace,
        copied: Option<&InstanceId>,
        default_tip: Option<&CommitId>,
    ) {
        let Some(copied) = copied else { return };
        let (project, provider_name) = (&workspace.repo_id, &workspace.provider);
        // Held by a build under way, whose image is the newer one.
        let Ok(mut building) = self.base_image_gates.of(project, provider_name).try_lock_owned() else { return };
        let image = match self.current_base_image(project, provider_name).await {
            Ok(Some(image)) if image.id == *copied => image,
            // One built since is the newer one.
            Ok(_) => return,
            Err(unread) => {
                warn!(
                    name: "base_image.unread",
                    %project,
                    error = unread.message,
                    "Couldn't read a project's base image to see whether it's due another"
                );
                return;
            }
        };
        if !due(&image, default_tip, *building, self.now_ms(), &self.timers) {
            return;
        }
        let (hub, project, provider_name) = (Arc::clone(self), project.clone(), provider_name.clone());
        tokio::spawn(async move {
            let built = hub.build_another_base_image(&project, &provider_name).await;
            *building = built.is_err().then(|| hub.now_ms());
        });
    }

    /// One that fails leaves the project the image it has.
    async fn build_another_base_image(
        self: &Arc<Self>,
        project: &RepoId,
        provider_name: &ProviderName,
    ) -> Result<(), ApiError> {
        let provider = self.provider(provider_name)?;
        self.build_base_image(project, provider_name, &provider).await?;
        self.destroy_base_images_past_keeping(project, provider_name, provider.as_ref()).await;
        Ok(())
    }

    /// One its provider can't destroy is left for the next hub to, as any instance is.
    async fn destroy_base_images_past_keeping(
        &self,
        project: &RepoId,
        provider_name: &ProviderName,
        provider: &dyn Provider,
    ) {
        let (repo, name) = (project.clone(), provider_name.clone());
        let past = match self.blocking(move |store| store.base_images_past_keeping(&repo, &name)).await {
            Ok(past) => past,
            Err(unread) => {
                warn!(
                    name: "base_image.past_unread",
                    %project,
                    error = unread.message,
                    "Couldn't read which of a project's base images to destroy"
                );
                return;
            }
        };
        for id in past {
            if let Err(left) = self.destroy_instance(provider, &id).await {
                warn!(
                    name: "base_image.past_left",
                    instance_id = %id,
                    error = left.message,
                    "Couldn't destroy a base image its project no longer keeps, which the next hub does"
                );
            }
        }
    }
}
