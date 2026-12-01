//! GitHub takes 60 such calls an hour from one address, which anything else on the machine counts against too, so the
//! hub keeps well under that, and stops for an hour once GitHub says it's limiting them.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use github::{NotRead, TokenOwner};
use protocol::client::ApiError;
use protocol::model::GithubAccountId;
use tracing::warn;

use super::GithubLogins;
use super::profiles::{Heard, ProfileDue};

/// A third of what GitHub takes, so anything else on the machine that asks GitHub with no login has the rest.
/// *Unconfirmed.*
pub(crate) const NOBODY_ASKS_AN_HOUR: usize = 20;

/// GitHub counts them by the hour. *Unconfirmed.*
const LIMITED_FOR: Duration = Duration::from_hours(1);

/// The hub's asks of GitHub with no login, and what they were told, kept in memory alone.
#[derive(Debug, Default)]
pub(crate) struct NobodyAsks {
    asked_at_ms: VecDeque<i64>,
    limited_until_ms: Option<i64>,
    /// Within the last [`PROFILE_READ_EVERY`](super::PROFILE_READ_EVERY).
    no_such_user: HashMap<GithubAccountId, i64>,
}

impl NobodyAsks {
    /// Lets go of what was said at `read_by` or before, so each is due again a day on, as an account GitHub named is.
    /// Then whether GitHub has said since that it has no user by `account`'s number.
    pub(super) fn no_such_user_since(&mut self, account: &GithubAccountId, read_by: i64) -> bool {
        self.no_such_user.retain(|_, said_at_ms| *said_at_ms > read_by);
        self.no_such_user.contains_key(account)
    }

    /// Keeps that it does if so.
    pub(super) fn may_ask(&mut self, now_ms: i64) -> bool {
        if self.limited_until_ms.is_some_and(|until_ms| now_ms < until_ms) {
            return false;
        }
        let hour_ms = i64::try_from(Duration::from_hours(1).as_millis()).unwrap_or(i64::MAX);
        while self.asked_at_ms.front().is_some_and(|&at_ms| at_ms <= now_ms.saturating_sub(hour_ms)) {
            self.asked_at_ms.pop_front();
        }
        if self.asked_at_ms.len() >= NOBODY_ASKS_AN_HOUR {
            return false;
        }
        self.asked_at_ms.push_back(now_ms);
        true
    }
}

impl GithubLogins {
    /// Anything but what the hub heard leaves the account as it was and decides nothing: GitHub limiting such calls
    /// stops them for [`LIMITED_FOR`], GitHub having no such user is kept so it's asked again a day on, and any other
    /// failure is asked again at the next check.
    pub(crate) fn nobody_read(
        &self,
        due: &ProfileDue,
        read: Result<TokenOwner, NotRead>,
        asked_at_ms: i64,
    ) -> Result<Option<Heard>, ApiError> {
        let owner = match read {
            Ok(owner) => owner,
            Err(NotRead::Limited) => {
                warn!(
                    name: "github.nobody_limited",
                    account = %due.account,
                    "GitHub is limiting calls with no login, so none is made for an hour"
                );
                let limited_for = i64::try_from(LIMITED_FOR.as_millis()).unwrap_or(i64::MAX);
                self.nobody.lock().limited_until_ms = Some(asked_at_ms.saturating_add(limited_for));
                return Ok(None);
            }
            Err(NotRead::NoSuchUser) => {
                warn!(
                    name: "github.nobody_unknown_user",
                    account = %due.account,
                    "GitHub says it has no such user as an account's, so it's asked again a day on"
                );
                self.nobody.lock().no_such_user.insert(due.account.clone(), asked_at_ms);
                return Ok(None);
            }
            Err(NotRead::Failed(e)) => {
                warn!(
                    name: "github.nobody_unasked",
                    account = %due.account,
                    error = e.message,
                    "Couldn't ask GitHub who an account is with no login"
                );
                return Ok(None);
            }
        };
        let Some(account) = self.store.github_account(&due.account)? else { return Ok(None) };
        if account.user.id != due.user || owner.user.id != due.user {
            return Ok(None);
        }
        let profile = account.installation.is_none().then_some(owner.profile);
        Ok(Some(Heard { account: due.account.clone(), username: owner.user.name, profile, at_ms: asked_at_ms }))
    }
}
