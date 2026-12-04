use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::client::HubNotice;
use protocol::client::accounts::AccountConnect;
use protocol::client::sessions::SessionAssignAccount;
use protocol::event::{EventBody, ExitReason, SessionEvent};
use protocol::model::{
    Account, AccountId, AgentKind, CacheRequest, CacheTtl, LoginToken, PromptCache, Seq, Session, SessionId, Workspace,
};
use protocol::prompt::Prompt;

use crate::hub::Hub;
use crate::hub::observations::SessionKey;
use crate::hub::stand_in_workers::{Asked, TIMEOUT, a_chat, a_turn, hub_with_stand_in_workers, the_agent_says};

pub(super) struct Chats {
    pub(super) hub: Arc<Hub>,
    pub(super) asked: Arc<Asked>,
}

impl Chats {
    pub(super) fn new(dir: &std::path::Path) -> Self {
        let (hub, asked) = hub_with_stand_in_workers(dir);
        Self { hub, asked }
    }

    /// Has the hub hold a login for Claude called `name`, whose token is its name in lower case, then `-token`.
    pub(super) async fn connect(&self, name: &str) -> Account {
        let token = LoginToken::new(format!("{}-token", name.to_lowercase()));
        let asked = AccountConnect { agent: AgentKind::Claude, name: name.to_string(), token, account: None };
        self.hub.account_connect(asked).await.unwrap()
    }

    pub(super) async fn another_chat(&self, workspace: &Workspace) -> SessionId {
        let unchanged = Settings::default();
        self.hub.session_create(workspace.id.clone(), AgentKind::Claude, unchanged, None).await.unwrap().id
    }

    /// Asks its model `asking` first, if anything. `None` when the launch was handed no login and runs under its
    /// machine's login.
    pub(super) async fn token_in_turn(&self, chat: &SessionId, asking: Option<CacheRequest>) -> Option<String> {
        let spec = a_turn(&self.hub, &self.asked, chat, Prompt::new("go"), asking).await;
        spec.login.map(|login| login.token.as_str().to_string())
    }

    pub(super) async fn crash(&self, chat: &SessionId) {
        let exited =
            EventBody::AgentExited { reason: ExitReason::Unexpected, code: Some(3), signal: None, stderr_tail: vec![] };
        the_agent_says(&self.hub, &self.asked, chat, [exited]).await;
    }

    pub(super) async fn refused_launch(&self, chat: &SessionId) -> String {
        self.hub.session_prompt(chat.clone(), None, Prompt::new("go"), None).await.unwrap();
        let failed = || {
            let failed = self.log(chat).into_iter().find_map(|e| {
                let EventBody::AgentExited { reason: ExitReason::StartFailed, stderr_tail, .. } = e.body else {
                    return None;
                };
                Some(stderr_tail)
            });
            failed.ok_or("the launch didn't fail")
        };
        waiting::task::until_ok(TIMEOUT, failed).await.join("\n")
    }

    pub(super) async fn assign(
        &self,
        chat: &SessionId,
        account: &AccountId,
        force: bool,
    ) -> Result<Session, protocol::client::ApiError> {
        let asked = SessionAssignAccount { id: chat.clone(), account: account.clone(), force };
        self.hub.session_assign_account(asked).await
    }

    pub(super) fn on(&self, chat: &SessionId) -> Option<AccountId> {
        self.record(chat).hub_account().cloned()
    }

    pub(super) fn record(&self, chat: &SessionId) -> Session {
        self.hub.store.get_session(chat).unwrap().session
    }

    pub(super) fn cache_held(&self, chat: &SessionId) -> Option<PromptCache> {
        let session_id = chat.clone();
        let of = SessionKey { workspace_id: self.record(chat).workspace_id, session_id };
        self.hub.observations.value_of::<crate::hub::observations::SessionCache>(&of).and_then(|cache| cache.held)
    }

    pub(super) fn log(&self, chat: &SessionId) -> Vec<SessionEvent> {
        self.hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap()
    }

    pub(super) fn launches(&self, chat: &SessionId) -> Vec<bool> {
        let resumed = |e: SessionEvent| {
            let EventBody::AgentStarted { resumed, .. } = e.body else { return None };
            Some(resumed)
        };
        self.log(chat).into_iter().filter_map(resumed).collect()
    }

    pub(super) fn found_expired(&self, chat: &SessionId) -> Vec<EventBody> {
        let expired = |e: SessionEvent| matches!(e.body, EventBody::CacheExpired { .. }).then_some(e.body);
        self.log(chat).into_iter().filter_map(expired).collect()
    }
}

pub(super) fn cold() -> CacheRequest {
    CacheRequest {
        sent_ms_ago: 0,
        ttl: Some(CacheTtl::FiveMinutes),
        read_tokens: 0,
        written_tokens: 20_000,
        model: None,
        first_for_prompt: true,
    }
}

/// Work, the default as the first added, and Personal. Nobody is logged in on the machines, so every launch runs
/// under a login the hub hands out. The chat has had a turn under Work, which wrote its conversation into the cache.
pub(super) struct TwoAccounts {
    pub(super) chats: Chats,
    pub(super) workspace: Workspace,
    pub(super) work: Account,
    pub(super) personal: Account,
    pub(super) chat: SessionId,
}

impl TwoAccounts {
    pub(super) async fn start(dir: &std::path::Path) -> Self {
        let chats = Chats::new(dir);
        let (work, personal) = (chats.connect("Work").await, chats.connect("Personal").await);
        let (workspace, chat) = a_chat(&chats.hub).await;
        assert_eq!(chats.token_in_turn(&chat.id, Some(cold())).await.as_deref(), Some("work-token"));
        assert!(chats.cache_held(&chat.id).is_some(), "its first turn left something cached");
        Self { chats, workspace, work, personal, chat: chat.id }
    }

    pub(super) async fn another_chat(&self) -> SessionId {
        self.chats.another_chat(&self.workspace).await
    }
}

pub(super) async fn announced_on(feed: &mut crate::hub::Notices, chat: &SessionId) -> AccountId {
    loop {
        let told = tokio::time::timeout(TIMEOUT, feed.recv()).await.expect("the chat to be announced as on an account");
        if let HubNotice::Session(told) = std::sync::Arc::unwrap_or_clone(told.expect("the feed goes on"))
            && told.id == *chat
            && let Some(account) = told.hub_account()
        {
            return account.clone();
        }
    }
}
