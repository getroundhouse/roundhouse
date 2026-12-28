use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::client::switches::Switch;
use protocol::mcp;
use protocol::model::{AgentDescription, AgentKind, SessionId, Workspace};
use protocol::prompt::Prompt;
use protocol::worker::ForwardMcp;
use providers::WorkerEnvironment;

use super::answer;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, a_chat, a_turn, hub_with_environment, hub_with_stand_in_workers};
use crate::hub::tests::described;
use crate::scheduling::RunCaller;

impl Hub {
    /// As from `chat`'s live run.
    pub(in crate::hub) async fn answer_forwarded(
        self: &Arc<Self>,
        chat: &SessionId,
        request: ForwardMcp,
    ) -> mcp::Response {
        let session = self.session_get(chat.clone()).await.unwrap();
        answer(self, &session, RunCaller::made_up(), request).await
    }
}

/// A running agent keeps the tools it was launched with, so only one launched after a setting changed has them or not.
/// Turning computer use off reaches one still running through the check before each call. *Unconfirmed:* the browser's
/// decision record leaves giving its tools to agents already running to later.
#[tokio::test]
async fn an_agent_is_given_the_browsers_and_the_computers_tools_only_if_its_launched_while_each_is_on() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let turned = [(false, false), (true, false), (false, true), (false, false)];
    let mut given = Vec::new();

    for (browser, computer) in turned {
        hub.set_test_switch(Switch::Browser, browser).await;
        hub.set_test_switch(Switch::Computer, computer).await;
        let (_, chat) = a_chat(&hub).await;
        let spec = a_turn(&hub, &asked, &chat.id, Prompt::new("hi"), None).await;
        given.push((spec.browser, spec.computer));
    }
    hub.browser.stop().await;

    assert_eq!(given, turned);
}

/// Whether a new chat's agent is given Codex's apps.
async fn given_apps(hub: &Arc<Hub>, asked: &Asked, workspace: &Workspace, agent: AgentKind) -> bool {
    let chat = hub.session_create(workspace.id.clone(), agent, Settings::default(), None).await.unwrap();
    a_turn(hub, asked, &chat.id, Prompt::new("hi"), None).await.codex_apps
}

#[tokio::test]
async fn a_codex_chat_gets_codex_apps_only_while_the_setting_is_on_and_other_agents_never_do() {
    let dir = tempfile::tempdir().unwrap();
    let codex = AgentDescription { kind: AgentKind::Codex, name: "Codex".into(), ..described() };
    let agents = vec![described(), codex];
    let (hub, asked) = hub_with_environment(dir.path(), WorkerEnvironment::HUB_MACHINE, agents);
    let (workspace, _) = a_chat(&hub).await;

    for on in [false, true] {
        hub.set_test_switch(Switch::CodexApps, on).await;
        assert_eq!(given_apps(&hub, &asked, &workspace, AgentKind::Codex).await, on);
        assert!(!given_apps(&hub, &asked, &workspace, AgentKind::Claude).await);
    }
}
