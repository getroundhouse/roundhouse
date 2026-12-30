use protocol::client::accounts;
use protocol::model::{Account, AccountId, AgentKind, LoginToken};

use super::{Connection, Result};

impl Connection {
    /// A new account called `name`, or with `account`, in place of that account's login, as renewing it does.
    pub fn account_connect(
        &self,
        agent: AgentKind,
        name: &str,
        token: LoginToken,
        account: Option<AccountId>,
    ) -> Result<Account> {
        self.call(accounts::AccountConnect { agent, name: name.to_string(), token, account })
    }

    /// Forgets the login the hub holds for `id`, and keeps the account's record.
    pub fn account_disconnect(&self, id: &AccountId) -> Result<Account> {
        self.call(accounts::AccountDisconnect { id: id.clone() })
    }
}
