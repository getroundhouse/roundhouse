use protocol::client::{accounts, sessions};
use protocol::model::{Account, AccountId, AgentKind, HubSettings, LoginToken, Reserve, Session, SessionId};

use super::{Connection, Result};

impl Connection {
    /// The account chats of this agent kind are put on while they're on none.
    pub fn account_set_default(&self, agent: AgentKind, account: &AccountId) -> Result<HubSettings> {
        self.call(accounts::AccountSetDefault { agent, account: account.clone() })
    }

    /// Puts chats of this agent kind on accounts by how much of its week each has to spare.
    pub fn account_set_automatic(&self, agent: AgentKind) -> Result<HubSettings> {
        self.call(accounts::AccountSetAutomatic { agent })
    }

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

    pub fn account_set_reserve(&self, account: &AccountId, reserve: Option<Reserve>) -> Result<Account> {
        self.call(accounts::AccountSetReserve { account: account.clone(), reserve })
    }

    /// With `force`, an agent that counts as running under another account is stopped rather than refused with
    /// `NeedsForce`.
    pub fn session_assign_account(&self, id: &SessionId, account: &AccountId, force: bool) -> Result<Session> {
        self.call(sessions::SessionAssignAccount { id: id.clone(), account: account.clone(), force })
    }
}
