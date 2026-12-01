use client_core::records::Snapshot;
use client_core::{ClientError, refusals};
use gpui_kit::App;
use protocol::client::ErrorCode;
use protocol::model::{GithubSettings, GithubSignInStatus, GithubUserCode};

use super::sign_in::SignInPanel;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Stands<'a> {
    Starting,
    NotStarted(&'a str),
    /// Waiting for `code` to be entered at `address`, until `until`, if the time can be said.
    Waiting {
        code: &'a GithubUserCode,
        address: &'a str,
        until: Option<String>,
    },
    /// Signed in. `name` is the account's once its record is here, and it's the default if `default`.
    Approved {
        name: Option<String>,
        default: bool,
    },
    Refused,
    /// Its code ended first, or the hub stopped while it waited. The panel has one sentence for both.
    Ended,
    Cancelled,
    Failed(&'a str),
    /// The hub has no record of it, as once another sign-in has started since it ended.
    Gone,
    /// It's in a state from a newer hub.
    Unknown,
}

impl<'a> Stands<'a> {
    pub(super) fn of(
        panel: &'a SignInPanel,
        records: &'a Snapshot,
        github: Option<&GithubSettings>,
        cx: &App,
    ) -> Stands<'a> {
        if let Some(why) = &panel.not_started {
            return Stands::NotStarted(why);
        }
        let Some(sign_in) = records.github_sign_in(&panel.id) else {
            return if panel.starting { Stands::Starting } else { Stands::Gone };
        };
        match &sign_in.status {
            GithubSignInStatus::Waiting { code, address, code_ends_at_ms } => {
                Stands::Waiting { code, address, until: look::time_of_day(*code_ends_at_ms, cx) }
            }
            GithubSignInStatus::Approved { account } => Stands::Approved {
                name: records.github_account(account).map(|account| records.github_username(account).to_string()),
                default: github.is_some_and(|github| github.account.as_ref() == Some(account)),
            },
            GithubSignInStatus::Refused => Stands::Refused,
            GithubSignInStatus::Ended => Stands::Ended,
            GithubSignInStatus::Cancelled => Stands::Cancelled,
            GithubSignInStatus::Failed { message } => Stands::Failed(message),
            GithubSignInStatus::Unknown => Stands::Unknown,
        }
    }

    pub(super) fn may_wait(&self) -> bool {
        matches!(self, Stands::Starting | Stands::Waiting { .. })
    }

    pub(super) fn may_try_again(&self) -> bool {
        matches!(self, Stands::NotStarted(_) | Stands::Refused | Stands::Ended | Stands::Failed(_))
    }

    pub(super) fn title(&self) -> &'static str {
        if matches!(self, Stands::Approved { .. }) { "Signed in with GitHub" } else { "Sign in with GitHub" }
    }

    pub(super) fn lead(&self, again: Option<&str>) -> String {
        match self {
            Stands::Starting => "Asking GitHub for a code…".to_string(),
            Stands::NotStarted(why) | Stands::Failed(why) => why.to_string(),
            Stands::Waiting { .. } => match again {
                Some(name) => format!(
                    "Enter this code on GitHub, signed in as {name}, in a browser on any device. Roundhouse never \
                     sees your password."
                ),
                None => "Enter this code on GitHub, in a browser on any device. Roundhouse never sees your password."
                    .to_string(),
            },
            Stands::Approved { name: Some(name), default: true } => {
                format!(
                    "Signed in as {name}. It's the default, so agents push as it wherever Roundhouse sets up GitHub."
                )
            }
            Stands::Approved { name: Some(name), default: false } => format!("Signed in as {name}."),
            Stands::Approved { name: None, .. } => "Signed in.".to_string(),
            Stands::Refused => "You refused it on GitHub, so nothing was connected.".to_string(),
            Stands::Ended => {
                "The sign-in ended before it was approved on GitHub, so nothing was connected. Sign in again for a \
                 new code."
                    .to_string()
            }
            Stands::Cancelled => "It was cancelled, so nothing was connected.".to_string(),
            Stands::Gone => "The hub no longer has this sign-in, as once another has started since.".to_string(),
            Stands::Unknown => {
                "The hub says something of this sign-in that this version of Roundhouse can't read.".to_string()
            }
        }
    }
}

pub(super) fn waiting(until: Option<&str>) -> String {
    match until {
        Some(until) => format!("Waiting for you to approve it on GitHub. The code works until {until}."),
        None => "Waiting for you to approve it on GitHub.".to_string(),
    }
}

pub(super) fn not_started(e: &ClientError) -> String {
    match e {
        ClientError::Api(api) if api.code == ErrorCode::Conflict => {
            "As many sign-ins as the hub allows are waiting. Finish or cancel one, then try again.".to_string()
        }
        e => refusals::couldnt("start signing in", e),
    }
}
