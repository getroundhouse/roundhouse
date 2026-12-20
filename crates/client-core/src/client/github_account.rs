use protocol::client::github_accounts;
use protocol::model::{
    GhLogin, GithubAccount, GithubAccountId, GithubSignIn, GithubSignInId, GithubToken, HubSettings, MachineLogins,
};

use super::{Connection, Result};

impl Connection {
    /// A new account, or with `account`, in place of that account's login, as renewing it does.
    pub fn github_account_connect(
        &self,
        token: GithubToken,
        account: Option<GithubAccountId>,
    ) -> Result<GithubAccount> {
        self.call(github_accounts::GithubAccountConnect { token, id: account })
    }

    pub fn hub_gh_login(&self) -> Result<GhLogin> {
        self.call(github_accounts::HubGhLogin)
    }

    pub fn hub_machine_logins(&self) -> Result<MachineLogins> {
        self.call(github_accounts::HubMachineLogins)
    }

    pub fn github_account_connect_gh(&self) -> Result<GithubAccount> {
        self.call(github_accounts::GithubAccountConnectGh)
    }

    /// Forgets the account's login, and keeps its record.
    pub fn github_account_disconnect(&self, id: &GithubAccountId) -> Result<GithubAccount> {
        self.call(github_accounts::GithubAccountDisconnect { id: id.clone() })
    }

    /// `None` makes each machine's own login the default.
    pub fn github_account_set_default(&self, account: Option<GithubAccountId>) -> Result<HubSettings> {
        self.call(github_accounts::GithubAccountSetDefault { apply_to: Vec::new(), account })
    }

    /// `id` is a new one from [`new_github_sign_in_id`]. Its record says the code to type and where.
    pub fn github_sign_in_start(&self, id: &GithubSignInId) -> Result<GithubSignIn> {
        self.call(github_accounts::GithubSignInStart { id: id.clone() })
    }

    pub fn github_sign_in_cancel(&self, id: &GithubSignInId) -> Result<GithubSignIn> {
        self.call(github_accounts::GithubSignInCancel { id: id.clone() })
    }
}

/// A new ID for a sign-in with GitHub, chosen by the client, so sending its start again is the same sign-in.
pub fn new_github_sign_in_id() -> GithubSignInId {
    GithubSignInId::from(uuid::Uuid::new_v4().to_string())
}
