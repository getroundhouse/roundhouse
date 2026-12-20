//! Building a project's base image again once a workspace made from it finds it old.

use std::sync::Arc;
use std::time::Duration;

use protocol::client::ApiError;
use protocol::model::{CommitId, InstanceId, ProjectId, ProviderName, RepositoryId, Workspace};
use providers::Provider;
use tracing::warn;

use super::super::Hub;
use crate::store::BaseImage;

/// How old a project's base image is, by the hub's clock, before a workspace made from it has another built.
#[derive(Clone, Copy, Debug)]
pub(in super::super) struct Ages {
    /// Where a repository's default branch has moved since. A build of another that failed isn't tried again sooner
    /// than this either.
    pub(in super::super) behind: Duration,
    /// Whatever has changed.
    pub(in super::super) old: Duration,
}

impl Ages {
    pub(in super::super) const DEFAULT: Self = Self {
        // Each workspace fetches as it starts, so an older image costs it only what it builds again. A day keeps that
        // small without a build for every commit. *Unconfirmed.*
        behind: Duration::from_hours(24),
        // So what an image holds besides the project, such as the agents' command lines, stays current. The owner
        // chose a week.
        old: Duration::from_hours(7 * 24),
    };
}

/// Whether another image is to be built in place of `image`: one that's old, whatever has changed, and one less old
/// where a repository's default branch has moved on from the commit it was built at. `default_tip` is that branch's
/// newest commit, and `None` where whoever asks doesn't know it. Not while a build that failed is recent, so a script
/// that fails isn't run again for every workspace made.
pub(super) fn due(
    image: &BaseImage,
    default_tip: Option<(&RepositoryId, &CommitId)>,
    failed_at_ms: Option<i64>,
    now_ms: i64,
    ages: Ages,
) -> bool {
    let since = |then_ms: i64| Duration::from_millis(u64::try_from(now_ms.saturating_sub(then_ms)).unwrap_or(0));
    if failed_at_ms.is_some_and(|failed| since(failed) < ages.behind) {
        return false;
    }
    let age = since(image.built_at_ms);
    let behind = default_tip.is_some_and(|(repo, tip)| image.commits.get(repo).is_some_and(|built| built != tip));
    age >= ages.old || (behind && age >= ages.behind)
}

impl Hub {
    /// Has another image built for the workspace's project on its provider where `copied`, the image the workspace
    /// was just made a copy of, is due one. On a task apart, so the workspace doesn't wait. `default_tip` is the
    /// newest commit of a repository's default branch, where the workspace started there.
    pub(in super::super) async fn renew_base_image(
        self: &Arc<Self>,
        workspace: &Workspace,
        copied: Option<&InstanceId>,
        default_tip: Option<&CommitId>,
    ) {
        let Some(copied) = copied else { return };
        let (project, provider_name) = (&workspace.project_id, &workspace.provider);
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
        let tip = workspace.repository_id.as_ref().zip(default_tip);
        if !due(&image, tip, *building, self.now_ms(), self.base_image_ages) {
            return;
        }
        let (hub, project, provider_name) = (Arc::clone(self), project.clone(), provider_name.clone());
        tokio::spawn(async move {
            let built = hub.build_another_base_image(&project, &provider_name).await;
            *building = built.is_err().then(|| hub.now_ms());
            drop(building);
            hub.publish_finished_build(&project).await;
        });
    }

    /// One that fails leaves the project the image it has.
    pub(super) async fn build_another_base_image(
        self: &Arc<Self>,
        project: &ProjectId,
        provider_name: &ProviderName,
    ) -> Result<InstanceId, ApiError> {
        let provider = self.provider(provider_name)?;
        let id = self.build_base_image(project, provider_name, &provider, "Automatic rebuild").await?;
        self.destroy_base_images_past_keeping(project, provider_name, provider.as_ref()).await;
        Ok(id)
    }

    /// One its provider can't destroy is left for the next hub to, as any instance is.
    pub(super) async fn destroy_base_images_past_keeping(
        &self,
        project: &ProjectId,
        provider_name: &ProviderName,
        provider: &dyn Provider,
    ) {
        let images = match self.read_project_images(project, provider_name, provider).await {
            Ok(images) => images.available,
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
        // Keep two actual images for this project. A missing disk can't serve as the backup.
        if images.len() <= 2 {
            return;
        }
        for id in &images[2..] {
            if let Err(left) = self.destroy_instance(provider, id).await {
                warn!(
                    name: "base_image.past_left",
                    instance_id = %id,
                    error = left.message,
                    "Couldn't destroy a base image its project no longer keeps, which the next hub does"
                );
            }
        }
        self.refresh_provider_images(provider_name, provider).await;
    }
}
