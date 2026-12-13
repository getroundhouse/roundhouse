use hub::{ToolServerScript, ToolServerStandIn};
use protocol::client::tool_servers::{ToolServerAdd, ToolServerEdit, ToolServerRemove};
use protocol::model::{
    ProjectId, ToolServer, ToolServerAuth, ToolServerAuthEdit, ToolServerAuthGiven, ToolServerId, ToolServerKey,
};

use crate::harness::TestHub;
use crate::runtime;

/// The key each server the harness adds with a key is given, which no test looks for.
const KEY: &str = "a-made-up-key";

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
    /// Adds `server` to every project as a client does, and edits what differs of one the hub has already, as a client
    /// does. One signed in to is written as it's given, since only a sign-in makes one.
    pub fn add(&self, server: &ToolServer) -> ToolServer {
        let ToolServer { id, name, url, auth, .. } = server.clone();
        let given = match &auth {
            ToolServerAuth::Key { header } => {
                ToolServerAuthGiven::Key { header: header.as_str().to_owned(), key: ToolServerKey::new(KEY) }
            }
            ToolServerAuth::Neither => ToolServerAuthGiven::Neither,
            ToolServerAuth::SignIn { .. } | ToolServerAuth::Unknown => {
                return self.0.hub.seed_tool_server(server, None).unwrap();
            }
        };
        let add = ToolServerAdd { id: id.clone(), name: name.to_string(), url: url.to_string(), auth: given.clone() };
        let had = self.0.ask(add).unwrap();
        if (&had.name, &had.url, &had.auth) == (&name, &url, &auth) {
            return had;
        }
        let auth = (had.url != url || had.auth != auth).then(|| match given {
            ToolServerAuthGiven::Key { header, key } => {
                ToolServerAuthEdit::Key { header, key: Some(key), url: url.to_string() }
            }
            ToolServerAuthGiven::Neither => ToolServerAuthEdit::Neither,
            ToolServerAuthGiven::Unknown => ToolServerAuthEdit::Unknown,
        });
        let name = (had.name != name).then(|| name.to_string());
        let url = (had.url != url).then(|| url.to_string());
        self.0.ask(ToolServerEdit { id, name, url, auth, saved_anyway: false }).unwrap()
    }

    pub fn remove(&self, id: &ToolServerId) {
        self.0.ask(ToolServerRemove { id: id.clone() }).unwrap();
    }

    pub fn set_for_project(&self, project: &ProjectId, servers: &[ToolServerId]) {
        self.0.hub.seed_project_tool_servers(project, servers).unwrap();
    }

    pub fn check_sign_ins(&self) {
        let now_ms = self.0.clock.now_ms();
        runtime::block_on(self.0.hub.test_check_tool_sign_ins(now_ms));
    }

    pub fn secrets_holding(&self, needle: &str) -> usize {
        self.0.files.tool_server_secrets.holding(needle)
    }
}
