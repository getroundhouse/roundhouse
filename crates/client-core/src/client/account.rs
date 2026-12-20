use protocol::client::{accounts, sessions};
use protocol::model::{Account, AccountId, AgentKind, LoginToken, Session, SessionId};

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

    /// With `force`, an agent that counts as running under another account is stopped rather than refused with
    /// `NeedsForce`.
    pub fn session_assign_account(&self, id: &SessionId, account: &AccountId, force: bool) -> Result<Session> {
        self.call(sessions::SessionAssignAccount { id: id.clone(), account: account.clone(), force })
    }
}
