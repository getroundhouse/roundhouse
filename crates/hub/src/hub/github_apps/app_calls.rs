use std::sync::Arc;

use protocol::client::github_apps::GithubManifestCode;
use protocol::client::{ApiError, HubNotice};
use protocol::model::{GithubApp, GithubAppId, GithubAppSaid, RecordKey};
use tracing::warn;

use super::super::{Hub, off_thread};
use crate::github_logins::{AppChange, AppRemoved, GithubAccountChange};
use crate::hub::GithubAppSaid as Said;

impl Hub {
    /// The same code again finds the app it made, without asking GitHub. Returns the app's record as the look for its
    /// installations left it, or as it was kept when that fails, since the app is made either way.
    pub(crate) async fn github_app_make(&self, code: GithubManifestCode) -> Result<GithubApp, ApiError> {
        let (logins, asked) = (Arc::clone(&self.github_logins), code.clone());
        if let Some(app) = off_thread(move || logins.made_from(&asked)).await? {
            return self.app_record(app.id).await;
        }
        let made = self.github.make_app(&code).await?;
        let said = GithubAppSaid { slug: made.slug.clone(), name: made.name.clone(), owner: made.owner.clone() };
        let (logins, made_at_ms) = (Arc::clone(&self.github_logins), self.now_ms());
        let AppChange { app, changed } = off_thread(move || logins.keep_app(&made, &code)).await?;
        if changed {
            // What GitHub said of it as it made it, as it would say asked as the app.
            self.observation_read::<Said>(app.id, said, made_at_ms).await;
            self.notify(HubNotice::GithubApp(app.clone()));
        }
        match self.look_at_app(app.id, true).await {
            Ok(looked) => Ok(looked),
            Err(e) => {
                warn!(
                    name: "github.app_not_looked_for",
                    app = %app.id,
                    error = e.message,
                    "Made the app, but couldn't look for where it's installed"
                );
                Ok(app)
            }
        }
    }

    pub(crate) async fn github_app_installations_connect(&self, id: GithubAppId) -> Result<GithubApp, ApiError> {
        self.look_at_app(id, true).await
    }

    pub(crate) async fn github_app_remove(&self, id: GithubAppId) -> Result<GithubApp, ApiError> {
        let (logins, clock) = (Arc::clone(&self.github_logins), self.clock().clone());
        let AppRemoved { app, rev, accounts } = off_thread(move || logins.remove_app(id, clock.now_ms())).await?;
        for account in accounts {
            self.announce_github_account(GithubAccountChange { account, changed: true, settings: None });
        }
        self.notify(HubNotice::Removed { record: RecordKey::GithubApp { id }, rev });
        self.app_observations_gone(id).await;
        Ok(app)
    }
}
