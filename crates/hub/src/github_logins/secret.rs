use std::io;

use protocol::model::{GithubToken, GithubUserId};
use serde::{Deserialize, Serialize};

use crate::login_files::{LoginSecret, Stored};
use crate::store::later_ms;
use github::{GithubAppKey, GithubRefreshToken, Granted};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GithubLogin {
    /// A token the person made on GitHub and gave a client.
    Token(GithubToken),
    /// What signing in with GitHub gave.
    SignIn(SignedIn),
    /// An installation's token, as the hub made it from its app's key.
    Installation(InstallationToken),
    /// An app of your own's key, which is no account's login.
    App(GithubAppKey),
    /// Holds no secret: the hub reads the token from `gh` as it checks its logins, and keeps it only in memory.
    Gh { user: GithubUserId },
}

impl GithubLogin {
    /// `None` for an app's key, which isn't an account's.
    pub(crate) fn token(&self) -> Option<&GithubToken> {
        match self {
            GithubLogin::Token(token) => Some(token),
            GithubLogin::SignIn(signed_in) => Some(&signed_in.token),
            GithubLogin::Installation(installation) => Some(&installation.token),
            GithubLogin::App(_) | GithubLogin::Gh { .. } => None,
        }
    }
}

/// Each end by the hub's clock, or `None` for one that doesn't end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SignedIn {
    pub(crate) token: GithubToken,
    #[serde(default)]
    pub(crate) token_ends_at_ms: Option<i64>,
    #[serde(default)]
    pub(crate) refresh: Option<GithubRefreshToken>,
    #[serde(default)]
    pub(crate) refresh_ends_at_ms: Option<i64>,
}

impl SignedIn {
    pub(crate) fn given(granted: Granted, granted_at_ms: i64) -> Self {
        let Granted { token, lasts, refresh } = granted;
        let (refresh, refresh_lasts) = refresh.map_or((None, None), |(refresh, lasts)| (Some(refresh), lasts));
        let ends = |lasts: Option<std::time::Duration>| lasts.map(|lasts| later_ms(granted_at_ms, lasts));
        Self { token, token_ends_at_ms: ends(lasts), refresh, refresh_ends_at_ms: ends(refresh_lasts) }
    }

    /// `None` where GitHub gave none or it has ended, so only signing in again gives a login that works once the token
    /// ends.
    pub(crate) fn renews_with(&self, now_ms: i64) -> Option<&GithubRefreshToken> {
        let ended = self.refresh_ends_at_ms.is_some_and(|ends_at_ms| ends_at_ms <= now_ms);
        self.refresh.as_ref().filter(|_| !ended)
    }
}

/// Ends an hour after GitHub gave it. Making another takes nothing from it, so the hub makes the next before it ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct InstallationToken {
    pub(crate) token: GithubToken,
    pub(crate) token_ends_at_ms: i64,
}

/// A JSON object whose `format` says which form it's in. A form only a newer build knows is kept for it rather than
/// deleted, so going back to an older build loses no sign-in or app. A change that only adds a field keeps the form,
/// and one an older build would misread is a new form, so neither needs a migration.
#[derive(Serialize, Deserialize)]
#[serde(tag = "format", rename_all = "snake_case")]
enum Form {
    SignIn(SignedIn),
    Installation(InstallationToken),
    App {
        key: GithubAppKey,
    },
    Gh {
        user: GithubUserId,
    },
    #[serde(other)]
    Newer,
}

/// Anything else is kept as a JSON object of its [`Form`], which no token's text starts as, so the first byte tells the
/// two apart.
impl LoginSecret for GithubLogin {
    const DIR: &'static str = protocol::paths::GITHUB_LOGINS_DIR;

    fn to_bytes(&self) -> io::Result<Vec<u8>> {
        let form = match self {
            GithubLogin::Token(token) => return Ok(token.as_str().as_bytes().to_vec()),
            GithubLogin::SignIn(signed_in) => Form::SignIn(signed_in.clone()),
            GithubLogin::Installation(installation) => Form::Installation(installation.clone()),
            GithubLogin::App(key) => Form::App { key: key.clone() },
            GithubLogin::Gh { user } => Form::Gh { user: *user },
        };
        Ok(serde_json::to_vec(&form)?)
    }

    /// Text that isn't a JSON object is a token. A JSON object that isn't one of the forms it can be, such as one cut
    /// short, holds none.
    fn from_bytes(bytes: Vec<u8>) -> io::Result<Stored<Self>> {
        if bytes.first() == Some(&b'{') {
            return Ok(match serde_json::from_slice(&bytes) {
                Ok(Form::SignIn(signed_in)) => Stored::Secret(GithubLogin::SignIn(signed_in)),
                Ok(Form::Installation(installation)) => Stored::Secret(GithubLogin::Installation(installation)),
                Ok(Form::App { key }) => Stored::Secret(GithubLogin::App(key)),
                Ok(Form::Gh { user }) => Stored::Secret(GithubLogin::Gh { user }),
                Ok(Form::Newer) => Stored::Newer,
                Err(_) => Stored::Nothing,
            });
        }
        Ok(String::from_utf8(bytes)
            .map_or(Stored::Nothing, |token| Stored::Secret(GithubLogin::Token(GithubToken::new(token)))))
    }
}
