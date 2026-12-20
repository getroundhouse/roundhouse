use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::GithubUser;
use tracing::warn;

use super::super::{Hub, off_thread};
use crate::github_logins::{GithubAccountChange, Heard, ProfileDue, ReadFrom};
use crate::hub::{GithubProfile, GithubUsername};

impl Hub {
    /// Reads the profile `due` names, as of `checked_at_ms`, when the check that found it due ran, by the wall clock.
    pub(super) async fn read_profile(&self, due: ProfileDue, checked_at_ms: i64) {
        let heard = match &due.from {
            ReadFrom::Github(token) => {
                let asked_at_ms = checked_at_ms;
                let read = self.github.token_owner(token).await;
                let logins = Arc::clone(&self.github_logins);
                match off_thread(move || logins.profile_read(&due, read, asked_at_ms)).await {
                    Ok(heard) => heard,
                    Err(e) => {
                        return warn!(
                            name: "github.profile_unkept",
                            error = e.message,
                            "Couldn't keep who GitHub says an account is"
                        );
                    }
                }
            }
            ReadFrom::Nobody => {
                let asked_at_ms = checked_at_ms;
                let read = self.github.user_numbered(due.user).await;
                let logins = Arc::clone(&self.github_logins);
                match off_thread(move || logins.nobody_read(&due, read, asked_at_ms)).await {
                    Ok(heard) => heard,
                    Err(e) => {
                        return warn!(
                            name: "github.profile_unkept",
                            error = e.message,
                            "Couldn't keep who GitHub says an account is"
                        );
                    }
                }
            }
            ReadFrom::Bot(bot) => {
                Some(Heard { account: due.account.clone(), username: bot.clone(), profile: None, at_ms: checked_at_ms })
            }
        };
        if let Some(heard) = heard
            && let Err(e) = self.github_user_heard(heard).await
        {
            warn!(name: "github.profile_unkept", error = e.message, "Couldn't keep who GitHub says an account is");
        }
    }

    /// Returns `change` with the records as they are once that's kept and workers are sent the default, so the copies
    /// the hub announces are the newest.
    pub(in super::super) async fn github_user_connected(
        &self,
        change: GithubAccountChange,
        user: GithubUser,
        profile: Option<github::GithubProfile>,
        at_ms: i64,
    ) -> GithubAccountChange {
        let heard = Heard { account: change.account.id.clone(), username: user.name, profile, at_ms };
        if let Err(e) = self.github_user_heard(heard).await {
            warn!(
                name: "github.profile_unkept",
                error = e.message,
                "Couldn't keep who GitHub says a connected account is, so the next check asks"
            );
        }
        let store = Arc::clone(&self.store);
        let settling = change.clone();
        // Read again, so the copy announced is the newest, whatever changed it meanwhile.
        let settled = move || {
            let account = store.github_account(&settling.account.id)?.unwrap_or_else(|| settling.account.clone());
            let read_again = GithubAccountChange { account, ..settling };
            if read_again.settings.is_none() { Ok(read_again) } else { read_again.settled(&store) }
        };
        match off_thread(settled).await {
            Ok(settled) => settled,
            Err(e) => {
                warn!(
                    name: "github.settings_unread",
                    error = e.message,
                    "Couldn't read the settings a connected account changed"
                );
                change
            }
        }
    }

    /// Records the username and profile heard of an account, then works out what workers are sent again, since the
    /// default's is made from it.
    pub(super) async fn github_user_heard(&self, heard: Heard) -> Result<(), ApiError> {
        let Heard { account, username, profile, at_ms } = heard;
        self.observation_read::<GithubUsername>(account.clone(), username, at_ms).await.result()?;
        if let Some(profile) = profile {
            self.observation_read::<GithubProfile>(account, profile, at_ms).await.result()?;
        }
        let (logins, clock) = (Arc::clone(&self.github_logins), self.clock().clone());
        off_thread(move || logins.heard_of(clock.now_ms())).await
    }
}
