use protocol::client::ErrorCode;
use protocol::client::accounts::{AccountConnect, Choice};
use protocol::model::{AccountId, AgentKind, LoginToken};
use protocol::prompt::Prompt;

use super::switching::{agents, choose};
use crate::hub::Hub;
use crate::hub::stand_in_workers::{a_chat, a_turn};

async fn connect(hub: &Hub, agent: AgentKind, name: &str) -> AccountId {
    let token = LoginToken::new(format!("{name}-token"));
    hub.account_connect(AccountConnect { agent, name: name.into(), token, account: None }).await.unwrap().id
}

#[tokio::test]
async fn a_login_with_no_usage_to_spare_refuses_the_switch_before_stopping_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    a_turn(&hub, &asked, id, Prompt::new("plan"), None).await;
    let live = hub.live_session(id).await.unwrap();
    let current = hub.session_get(id.clone()).await.unwrap();
    let agent = AgentKind::Codex;
    let account = connect(&hub, agent, "Work").await;
    hub.reserve_all_for_test(account).await;
    hub.select_for_test(agent, Choice::Automatic).await;
    let error = live.switch_agent(choose(&current, agent)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.message, crate::logins::NO_ACCOUNT_TO_SPARE);
    assert!(live.agent_running());
    assert_eq!(live.agent(), AgentKind::Claude);
}

#[tokio::test]
async fn returning_to_an_agent_on_automatic_chooses_from_the_accounts_available_now() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let agent = AgentKind::Claude;
    let work = connect(&hub, agent, "Work").await;
    hub.select_for_test(agent, Choice::Automatic).await;
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    let live = hub.live_session(id).await.unwrap();
    let first = a_turn(&hub, &asked, id, Prompt::new("plan"), None).await;
    assert_eq!(first.login.unwrap().token.as_str(), "Work-token");
    let before = hub.session_get(id.clone()).await.unwrap();
    assert_eq!(before.hub_account(), Some(&work));
    assert!(before.placed_automatically);

    let switched = live.switch_agent(choose(&before, AgentKind::Codex)).await.unwrap();
    assert!(switched.hub_account().is_none() && !switched.placed_automatically);
    let other = a_turn(&hub, &asked, id, Prompt::new("review"), None).await;
    assert!(other.login.is_none());
    let personal = connect(&hub, agent, "Personal").await;
    hub.reserve_all_for_test(work).await;

    let current = hub.session_get(id.clone()).await.unwrap();
    live.switch_agent(choose(&current, agent)).await.unwrap();
    let back = a_turn(&hub, &asked, id, Prompt::new("continue"), None).await;

    assert_eq!(back.login.unwrap().token.as_str(), "Personal-token");
    let after = hub.session_get(id.clone()).await.unwrap();
    assert_eq!(after.hub_account(), Some(&personal));
    assert!(after.placed_automatically);
}
