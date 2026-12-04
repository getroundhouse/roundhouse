use client_core::{ClientError, refusals};
use gpui_kit::{App, SharedString};
use protocol::model::{GithubLoginKind, GithubUsername, HeldGithubLogin, SentCredential, UnusableLogin};

pub(super) const ABOUT: &str = "Who Roundhouse is on GitHub: signing in with GitHub, tokens, GitHub Apps, gh's \
                                login on this computer, and the default account.";

/// What Added says of itself under its heading. *Unconfirmed.*
pub(super) fn added_says() -> String {
    format!(
        "Who Roundhouse is on GitHub. It reads pull requests as the default, and agents on the providers it sets up \
         push and open pull requests as it. Providers says who agents are on this {}.",
        crate::names::MACHINE,
    )
}

/// What Added says while the hub holds no GitHub account. *Unconfirmed.*
pub(super) fn none_added() -> String {
    format!(
        "None yet. Without one, Roundhouse can't read pull requests, and agents on the providers it sets up can't push \
         or use gh. Connect one, such as gh's login on this {}.",
        crate::names::MACHINE,
    )
}

pub(super) const NO_HUB: &str = "There's no hub to ask.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Standing {
    /// `ends` is the day a token ends, if its row has to say, since nothing renews it.
    Works { ends: Option<String> },
    /// A token, so it needs a new one.
    Ended { on: String },
    /// A sign-in, which the hub renews every minute, or the default's installation, whose next token it's making.
    Renewing,
    /// A sign-in that can't be renewed, so it needs signing in again.
    SignInAgain,
    /// The hub holds no login for it.
    Disconnected,
    /// It can't be used, for a reason no record says, such as a login only a newer Roundhouse reads. What the hub says
    /// of it is above the rows.
    CantBeUsed,
    /// It's logged out, there's no `gh`, or GitHub refused its token.
    GhLoggedOut,
    /// `gh` there is logged in as another user now.
    GhOtherUser,
    /// The hub couldn't read it lately.
    GhUnread,
}

impl Standing {
    /// The record of an installation says nothing of when its token ends, so it works for as long as the hub holds it.
    pub(super) fn of(held: Option<&HeldGithubLogin>, now_ms: i64, cx: &App) -> Standing {
        let Some(held) = held else { return Standing::Disconnected };
        if held.needs_sign_in {
            return Standing::SignInAgain;
        }
        if held.works_at(now_ms) {
            return Standing::Works { ends: ends(held, cx) };
        }
        match held.how {
            GithubLoginKind::SignIn => Standing::Renewing,
            // `gh`'s login has no end on its record, so it works as far as the record says.
            GithubLoginKind::Token | GithubLoginKind::App | GithubLoginKind::Gh | GithubLoginKind::Unknown => {
                Standing::Ended { on: ended_on(held, cx) }
            }
        }
    }

    /// `held` is for when a token ends, which only the record says.
    pub(super) fn sent(sent: &SentCredential, held: Option<&HeldGithubLogin>, cx: &App) -> Standing {
        let why = match sent {
            SentCredential::Account { .. } => {
                return Standing::Works { ends: held.and_then(|held| ends(held, cx)) };
            }
            SentCredential::Blocked { why, .. } => why,
            SentCredential::NoAccount { .. } | SentCredential::Unknown => {
                return Standing::CantBeUsed;
            }
        };
        match why {
            UnusableLogin::Disconnected => Standing::Disconnected,
            UnusableLogin::Ended => Standing::Ended { on: held.map_or_default(|held| ended_on(held, cx)) },
            UnusableLogin::Renewing => Standing::Renewing,
            UnusableLogin::SignInAgain => Standing::SignInAgain,
            UnusableLogin::GhLoggedOut => Standing::GhLoggedOut,
            UnusableLogin::GhOtherUser => Standing::GhOtherUser,
            UnusableLogin::GhUnread => Standing::GhUnread,
            UnusableLogin::Newer | UnusableLogin::Unreadable | UnusableLogin::Unknown => Standing::CantBeUsed,
        }
    }

    pub(super) fn said(&self) -> Option<String> {
        match self {
            Standing::Works { ends } => ends.clone(),
            Standing::Ended { on } if on.is_empty() => Some("Ended".to_string()),
            Standing::Ended { on } => Some(format!("Ended {on}")),
            Standing::Renewing => Some("Renewing".to_string()),
            Standing::SignInAgain => Some("Needs signing in again".to_string()),
            Standing::Disconnected => Some("Disconnected".to_string()),
            Standing::CantBeUsed => Some("Can't be used".to_string()),
            Standing::GhLoggedOut => Some("gh is logged out".to_string()),
            Standing::GhOtherUser => Some("gh is another account now".to_string()),
            Standing::GhUnread => Some("Can't read gh".to_string()),
        }
    }

    pub(super) fn works(&self) -> bool {
        matches!(self, Standing::Works { .. })
    }
}

/// The day a token ends, since nothing renews it. Nothing for a sign-in or an installation, whose token the hub makes
/// again itself.
fn ends(held: &HeldGithubLogin, cx: &App) -> Option<String> {
    let renewed = matches!(held.how, GithubLoginKind::SignIn | GithubLoginKind::App);
    let on = held.ends_at_ms.filter(|_| !renewed).and_then(|ends_at_ms| look::date(ends_at_ms, cx));
    on.map(|on| format!("Ends {on}"))
}

/// Empty when its record says no end.
fn ended_on(held: &HeldGithubLogin, cx: &App) -> String {
    held.ends_at_ms.and_then(|ends_at_ms| look::date(ends_at_ms, cx)).unwrap_or_default()
}

pub(super) fn connected_by(how: GithubLoginKind) -> SharedString {
    match how {
        GithubLoginKind::SignIn => "Signed in".into(),
        GithubLoginKind::Token => "Token".into(),
        GithubLoginKind::App => super::app_words::APP.into(),
        GithubLoginKind::Gh => gh_on_this_machine().into(),
        // A way a newer hub connects one.
        GithubLoginKind::Unknown => "Another way".into(),
    }
}

/// This one, as the page is only drawn of a hub the app reaches.
pub(super) fn gh_on_this_machine() -> String {
    format!("gh on this {}", crate::names::MACHINE)
}

/// The button that has the hub use `gh`'s login, which is `username`'s, as an account's login. *Unconfirmed.*
pub(super) fn use_gh(username: &GithubUsername) -> String {
    format!("Use {username}'s login")
}

/// What Connect account's panel says of using `gh`'s login, which is `username`'s. *Unconfirmed.*
pub(super) fn gh_choice_says(username: &GithubUsername) -> SharedString {
    format!(
        "gh on this {} is logged in as {username}. Roundhouse reads its token from gh when it needs it and keeps no \
         copy, so logging gh out stops Roundhouse too.",
        crate::names::MACHINE,
    )
    .into()
}

pub(super) fn disconnect_asks(name: &str) -> String {
    format!("Disconnect {name}?")
}

pub(super) fn disconnect_says(default: bool) -> &'static str {
    if default {
        "Roundhouse forgets the account and its login, so using it again takes connecting it again. The login isn't \
         revoked on GitHub, so it still works wherever else it's kept. Then there's no default, so Roundhouse can't read \
         pull requests, and agents on the providers it sets up can't push, until you make another account the default."
    } else {
        "Roundhouse forgets the account and its login, so using it again takes connecting it again. The login isn't \
         revoked on GitHub, so it still works wherever else it's kept."
    }
}

pub(super) fn couldnt(what: &str, e: &ClientError) -> String {
    if e.is_not_found() {
        return refusals::gone("account");
    }
    refusals::couldnt(what, e)
}
