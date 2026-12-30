use std::sync::Arc;

use protocol::client::accounts::AccountConnect;
use protocol::client::chat_controls::{ChatControlState, ChatControlsClient, MoveRefusal};
use protocol::event::{ChatEvent, EventBody, ExitReason};
use protocol::model::{
    Account, AccountId, AgentKind, CacheRequest, CacheTtl, ChatId, LoginToken, PromptCache, RunId, Seq, Workspace,
};
use protocol::prompt::Prompt;

use crate::hub::Hub;
use crate::hub::stand_in_workers::{
    self, Asked, TIMEOUT, a_chat, a_turn, create_chat, hub_with_stand_in_workers, sends, the_agent_says,
};

pub(super) struct Chats {
    pub(super) hub: Arc<Hub>,
    pub(super) asked: Arc<Asked>,
    pub(super) client: rrpc::Client,
}

impl Chats {
    pub(super) fn new(dir: &std::path::Path) -> Self {
        let (hub, asked) = hub_with_stand_in_workers(dir);
        let client = hub.seven_for_test("desktop", tokio::runtime::Handle::current());
        Self { hub, asked, client }
    }

    /// Has the hub hold a login for Claude called `name`, whose token is its name in lower case, then `-token`.
    pub(super) async fn connect(&self, name: &str) -> Account {
        let token = LoginToken::new(format!("{}-token", name.to_lowercase()));
        let asked = AccountConnect { agent: AgentKind::Claude, name: name.to_string(), token, account: None };
        self.hub.account_connect(asked).await.unwrap()
    }

    pub(super) async fn another_chat(&self, workspace: &Workspace) -> ChatId {
        create_chat(&self.hub, &workspace.id, AgentKind::Claude).await.id
    }

    /// Asks its model `asking` first, if anything. `None` when the launch was handed no login and runs under its
    /// machine's login.
    pub(super) async fn token_in_turn(&self, chat: &ChatId, asking: Option<CacheRequest>) -> Option<String> {
        let spec = a_turn(&self.hub, &self.asked, chat, Prompt::new("go"), asking).await;
        spec.login.map(|login| login.token.as_str().to_string())
    }

    pub(super) async fn crash(&self, chat: &ChatId) {
        let exited =
            EventBody::AgentExited { reason: ExitReason::Unexpected, code: Some(3), signal: None, stderr_tail: vec![] };
        the_agent_says(&self.hub, &self.asked, chat, [exited]).await;
    }

    pub(super) async fn refused_launch(&self, chat: &ChatId) -> String {
        sends(&self.hub, chat, Prompt::new("go")).await;
        let failed = || {
            let failed = self.log(chat).into_iter().find_map(|e| {
                let EventBody::AgentExited { reason: ExitReason::StartFailed, stderr_tail, .. } = e.body else {
                    return None;
                };
                Some(stderr_tail)
            });
            failed.ok_or("the launch didn't fail")
        };
        let why = waiting::task::until_ok(TIMEOUT, failed).await.join("\n");
        the_agent_says(&self.hub, &self.asked, chat, []).await;
        why
    }

    pub(super) async fn assign(
        &self,
        chat: &ChatId,
        account: &AccountId,
        interrupt: Option<RunId>,
    ) -> Result<(), MoveRefusal> {
        let api = ChatControlsClient::new(self.client.clone());
        api.assign_account(chat.clone(), account.clone(), interrupt).await.unwrap()
    }

    pub(super) fn on(&self, chat: &ChatId) -> Option<AccountId> {
        self.hub.store.chat_account(chat).unwrap()
    }

    pub(super) async fn controls(&self, chat: &ChatId) -> ChatControlState {
        ChatControlsClient::new(self.client.clone()).state(chat.clone()).snapshot().await.unwrap()
    }

    pub(super) async fn watch(&self, chat: &ChatId) -> rrpc::Watch<ChatControlState, ChatControlState> {
        ChatControlsClient::new(self.client.clone()).state(chat.clone()).watch().await.unwrap()
    }

    pub(super) fn cache_held(&self, chat: &ChatId) -> Option<PromptCache> {
        stand_in_workers::cache_held(&self.hub, chat)
    }

    pub(super) fn log(&self, chat: &ChatId) -> Vec<ChatEvent> {
        self.hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap()
    }

    pub(super) fn launches(&self, chat: &ChatId) -> Vec<bool> {
        let resumed = |e: ChatEvent| {
            let EventBody::AgentStarted { resumed, .. } = e.body else { return None };
            Some(resumed)
        };
        self.log(chat).into_iter().filter_map(resumed).collect()
    }

    pub(super) fn found_expired(&self, chat: &ChatId) -> Vec<EventBody> {
        let expired = |e: ChatEvent| matches!(e.body, EventBody::CacheExpired { .. }).then_some(e.body);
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
    pub(super) chat: ChatId,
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

    pub(super) async fn another_chat(&self) -> ChatId {
        self.chats.another_chat(&self.workspace).await
    }
}
