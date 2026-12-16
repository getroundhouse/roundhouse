use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::event::EventBody;
use protocol::fixtures::mcp::{body, said};
use protocol::link::Link;
use protocol::mcp::{Answer, Headers, Reply};
use protocol::model::{AgentKind, Session, SessionId};
use protocol::prompt::Prompt;
use protocol::worker::{AskReply, ForwardMcp, WorkerAsk};
use serde_json::{Value, json};

use super::super::{Caller, wire};
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, TIMEOUT, hub_with_stand_in_workers, the_agent_says};
use crate::hub::tests::hub_in;
use crate::worker_link::WorkerLink;

pub(super) struct Server {
    pub(super) hub: Arc<Hub>,
    pub(super) link: Arc<WorkerLink>,
    pub(super) dir: tempfile::TempDir,
}

impl Server {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self { hub: hub_in(dir.path()), link: WorkerLink::unconnected(), dir }
    }

    pub(super) fn foreign_chat(&self) -> Session {
        let hub = &self.hub;
        hub.store.add_project(&"other".into(), &"repo-other".into(), "Site", "/other", 0).unwrap();
        let mut workspace = protocol::fixtures::workspace("elsewhere");
        workspace.project_id = "other".into();
        workspace.path = Some("/other".into());
        hub.store
            .insert_workspace(&workspace, &crate::store::WorkspacePlacement::local_checkout("/other"), None)
            .unwrap();
        let mut foreign = hub.store.get_session(&"s".into()).unwrap();
        foreign.session.id = "foreign".into();
        foreign.session.workspace_id = workspace.id;
        hub.store.insert_session(&foreign, None).unwrap();
        foreign.session
    }

    pub(super) async fn serve(&self, headers: &Headers, body: &[u8]) -> Reply {
        let session = self.hub.session_get("s".into()).await.unwrap();
        let caller = Caller { hub: &self.hub, session: &session, link: &self.link, key: crate::hub::new_id().into() };
        wire::serve(&caller, headers, body, None).await
    }

    pub(super) async fn forward(&self, key: &str, headers: Headers, body: &[u8]) -> Value {
        let ask = ForwardMcp {
            question_run: None,
            key: key.into(),
            headers,
            body: String::from_utf8(body.to_vec()).unwrap(),
        };
        let reply = self.hub.answer_ask(&"w".into(), &self.link, "s".into(), WorkerAsk::ForwardMcp(ask)).await.unwrap();
        let AskReply::Mcp(response) = reply else { panic!("expected an MCP reply") };
        assert_eq!(response.status, 200, "{response:?}");
        response.body.unwrap()
    }
}

pub(super) async fn answered(server: &Server, headers: &Headers, body: &[u8]) -> Answer {
    let Reply::Answer(answer) = server.serve(headers, body).await else { panic!("a request is answered") };
    answer
}

pub(super) fn problem(result: &Value) -> Value {
    assert_eq!(result["isError"], true, "{result}");
    assert!(result.get("structuredContent").is_none());
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

pub(super) struct Working {
    pub(super) server: Server,
    pub(super) asked: Arc<Asked>,
    pub(super) id: SessionId,
    pub(super) chat: String,
}

impl Working {
    pub(super) async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        hub.store.add_project(&"second".into(), &"repo-second".into(), "second", "/second", 0).unwrap();
        let workspace = hub.workspace_create("second".into(), None, None, None).await.unwrap();
        let chat = hub.session_create(workspace.id, AgentKind::Claude, Settings::default(), None).await.unwrap();
        let id = chat.id;
        let (seq, _) = hub.session_prompt(id.clone(), None, Prompt::new("work"), None).await.unwrap();
        waiting::task::until(TIMEOUT, "working", || !asked.prompts_given(&id).is_empty()).await;
        the_agent_says(&hub, &asked, &id, [EventBody::PromptTaken { prompt: seq }]).await;
        let server = Server { hub, dir, link: super::chats::with_log() };
        Self { server, asked, chat: Link::Session(id.clone()).to_string(), id }
    }

    pub(super) fn restarted(mut self) -> Self {
        use crate::hub::stand_in_workers::hub_with_stand_in_workers_reading;
        drop(self.server.hub);
        let (hub, asked) =
            hub_with_stand_in_workers_reading(self.server.dir.path(), crate::hub::tests::NO_GITHUB, true, |_| None);
        self.server.hub = hub;
        self.asked = asked;
        self.server.link = WorkerLink::unconnected();
        self
    }

    pub(super) async fn call(&self, key: &str, name: &str, args: &Value) -> Value {
        let call = body("tools/call", &json!({"name":name,"arguments":args}));
        let answer = self.server.forward(key, said(), &call).await;
        answer["result"].clone()
    }

    pub(super) async fn success(&self, key: &str, name: &str, args: &Value) -> Value {
        let result = self.call(key, name, args).await;
        assert_eq!(result["isError"], false, "{result}");
        let record = &result["structuredContent"];
        assert_eq!(result["content"][0]["text"], record.to_string());
        record.clone()
    }
}
