use std::sync::Arc;

use tokio::task::JoinSet;
use tracing::{error, warn};

use super::super::{Hub, off_thread};
use super::credential::stopped;
use crate::github_logins::{Checked, Due, GithubAccountChange};
use crate::store::now_ms;

impl Hub {
    /// Only [`Hub::watch_github_logins`] checks, once the last check has finished, so none is renewed twice at once,
    /// which would send GitHub what renews its token after GitHub had revoked it. *Unconfirmed:* a check waiting for
    /// its renewals, so they run one at a time.
    pub(in super::super) async fn check_github_logins(self: &Arc<Self>, now_ms: i64) {
        let logins = Arc::clone(&self.github_logins);
        let Checked { due, changed, minting, apps, profiles, gh } = match off_thread(move || logins.check(now_ms)).await
        {
            Ok(checked) => checked,
            Err(e) => {
                warn!(name: "github.logins_unchecked", error = e.message, "Couldn't check the GitHub logins");
                return;
            }
        };
        for account in changed {
            self.announce_github_account(GithubAccountChange { account, changed: true, settings: None });
        }
        let (mut renewing, mut unwaited) = (JoinSet::new(), JoinSet::new());
        {
            // Held while the renewals start, so a stop either comes first, and none starts, or waits for them all.
            let stopped = self.github_checks_stopped.borrow();
            if *stopped {
                return;
            }
            for due in due {
                let hub = Arc::clone(self);
                renewing.spawn(async move { hub.renew_sign_in(due).await });
            }
            for due in minting {
                let hub = Arc::clone(self);
                unwaited.spawn(async move { hub.mint(due).await });
            }
            for app in apps {
                let hub = Arc::clone(self);
                unwaited.spawn(async move { hub.look_by_itself(app).await });
            }
            for due in profiles {
                let hub = Arc::clone(self);
                unwaited.spawn(async move { hub.read_profile(due, now_ms).await });
            }
            if gh {
                let hub = Arc::clone(self);
                unwaited.spawn(async move { hub.read_gh().await });
            }
        }
        let stopping = stopped(self.github_checks_stopped.subscribe());
        tokio::join!(joined(&mut renewing, "renewing a sign-in with GitHub"), async {
            // A stop doesn't wait for these, since GitHub revokes nothing as it makes an installation's token or says
            // who a token is, so what it gave and the hub dropped costs only another call, at the next hub's first
            // check.
            let what =
                "making an installation's token, looking for an app's, asking GitHub who an account is, or reading gh";
            tokio::select! {
                () = joined(&mut unwaited, what) => {}
                () = stopping => {}
            }
        });
    }

    /// One GitHub doesn't answer, or answers as may pass by the next try, is left for the next check, so a default
    /// whose token ends meanwhile blocks, saying it's being renewed.
    async fn renew_sign_in(&self, due: Due) {
        let renewal = match self.github.renew(&due.refresh).await {
            Ok(renewal) => renewal,
            Err(e) => {
                let why = e.message;
                warn!(
                    name: "github.unrenewed",
                    account = %due.account,
                    error = why,
                    "Couldn't renew a sign-in with GitHub, so the next check will"
                );
                return;
            }
        };
        let (logins, answered_at_ms) = (Arc::clone(&self.github_logins), now_ms());
        match off_thread(move || logins.renewed(&due, renewal, answered_at_ms)).await {
            Ok(Some(change)) => {
                self.announce_github_account(change);
            }
            Ok(None) => {}
            Err(e) => {
                error!(
                    name: "github.renewal_unkept",
                    error = e.message,
                    "Couldn't keep what renewing a sign-in with GitHub came to"
                );
            }
        }
    }
}

async fn joined(tasks: &mut JoinSet<()>, what: &str) {
    while let Some(ended) = tasks.join_next().await {
        if let Err(e) = ended {
            error!(name: "github.task_failed", task = what, error = %e, "A task about GitHub failed");
        }
    }
}
