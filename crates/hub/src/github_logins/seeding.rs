use github::GithubAppKey;
use protocol::client::ApiError;
use protocol::model::{GithubAccount, GithubApp, GithubLoginKind, GithubToken};

use super::{GithubLogin, GithubLogins, InstallationToken, SignedIn};

impl GithubLogins {
    pub(crate) fn seed_account(
        &self,
        account: &GithubAccount,
        token: Option<GithubToken>,
        now_ms: i64,
    ) -> Result<(), ApiError> {
        self.changing(now_ms, |files| {
            let Some(held) = account.held_login else {
                self.store.seed_github_account(account, None)?;
                return Ok(());
            };
            let secret = seeded_secret(account, held.how, held.ends_at_ms, token);
            files.connect(&secret, |file| {
                self.store.seed_github_account(account, Some(file))?;
                Ok(((), None))
            })
        })
    }

    pub(crate) fn seed_app(&self, app: &GithubApp, now_ms: i64) -> Result<(), ApiError> {
        self.changing(now_ms, |files| {
            let secret = GithubLogin::App(GithubAppKey::new("seeded-pem"));
            files.connect(&secret, |file| {
                self.store.seed_github_app(app, file)?;
                Ok(((), None))
            })
        })
    }

    pub(crate) fn republish(&self, now_ms: i64) {
        self.publish(&self.files.lock(), now_ms);
    }
}

fn seeded_secret(
    account: &GithubAccount,
    how: GithubLoginKind,
    ends_at_ms: Option<i64>,
    token: Option<GithubToken>,
) -> GithubLogin {
    let token = token.unwrap_or_else(|| GithubToken::new("ghp_seeded"));
    match how {
        GithubLoginKind::Token | GithubLoginKind::Unknown => GithubLogin::Token(token),
        GithubLoginKind::SignIn => GithubLogin::SignIn(SignedIn {
            token,
            token_ends_at_ms: ends_at_ms,
            refresh: None,
            refresh_ends_at_ms: None,
        }),
        GithubLoginKind::App => {
            GithubLogin::Installation(InstallationToken { token, token_ends_at_ms: ends_at_ms.unwrap_or(i64::MAX) })
        }
        GithubLoginKind::Gh => GithubLogin::Gh { user: account.user.id },
    }
}
