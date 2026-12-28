use hub::{ToolServerScript, ToolServerStandIn};
use protocol::client::tool_servers::ToolServerRemove;
use protocol::model::{ProjectId, SessionId, ToolServer, ToolServerId};

use crate::harness::TestHub;
use crate::runtime;

/// The tool servers added to the hub, and which projects have each one.
pub struct ToolServersHandle<'a>(&'a TestHub);

impl TestHub {
    /// Starts an in-process loopback [`ToolServerStandIn`] on the shared test runtime.
    #[must_use]
    pub fn start_tool_server(script: ToolServerScript) -> ToolServerStandIn {
        runtime::block_on(ToolServerStandIn::with(script))
    }

    pub fn tool_servers(&self) -> ToolServersHandle<'_> {
        ToolServersHandle(self)
    }
}

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on synthetic fixture failures")]
impl ToolServersHandle<'_> {
    /// Seeds a fixture shared by all projects.
    pub fn add(&self, server: &ToolServer) -> ToolServer {
        self.0.hub.seed_tool_server(server, None).unwrap()
    }

    pub fn add_to(&self, server: &ToolServer, project: &ProjectId) -> ToolServer {
        self.0.hub.seed_tool_server(server, Some(std::slice::from_ref(project))).unwrap()
    }

    pub fn remove(&self, id: &ToolServerId) {
        self.0.ask(ToolServerRemove { id: id.clone() }).unwrap();
    }

    pub fn set_for_project(&self, project: &ProjectId, servers: &[ToolServerId]) {
        self.0.hub.seed_project_tool_servers(project, servers).unwrap();
    }

    /// Waits for `chat`'s worker to have the servers, for a test that then says what its agent waits for.
    pub fn reach(&self, chat: &SessionId) {
        let reached = self.0.hub.seeded_tool_servers_reach(chat);
        runtime::block_on(waiting::task::for_signal("a worker to have the tool servers", reached)).unwrap();
    }

    pub fn check_sign_ins(&self) {
        let now_ms = self.0.clock.now_ms();
        runtime::block_on(self.0.hub.test_check_tool_sign_ins(now_ms));
    }

    pub fn secrets_holding(&self, needle: &str) -> usize {
        self.0.files.tool_server_secrets.holding(needle)
    }
}
