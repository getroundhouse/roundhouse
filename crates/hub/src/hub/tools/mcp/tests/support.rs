use std::sync::Arc;

use protocol::attachment::{Attachment, AttachmentBytes, MediaType, NewAttachment};
use protocol::capability::settings::Settings;
use protocol::client::ApiError;
use protocol::event::EventBody;
use protocol::fixtures::mcp::{body, said};
use protocol::link::Link;
use protocol::mcp::{Answer, Headers, Reply};
use protocol::model::{AgentKind, Seq, Session, SessionId};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::{ForwardMcp, ReadToolFiles, ToolFile, ToolFileKind, ToolFiles};
use serde_json::{Value, json};

use super::super::{Caller, wire};
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, hub_with_stand_in_workers, sends, the_agent_says};
use crate::hub::tests::{hub_in, hub_in_again};
use crate::scheduling::RunCaller;

/// The calls come from `s`, in `w`.
pub(super) struct Server {
    pub(super) hub: Arc<Hub>,
    pub(super) from: RunCaller,
    pub(super) dir: tempfile::TempDir,
}

impl Server {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self::on(hub_in(dir.path()), dir)
    }

    /// No worker the hub holds made these calls, so one that asks for a file fails.
    pub(super) fn on(hub: Arc<Hub>, dir: tempfile::TempDir) -> Self {
        Self { hub, from: RunCaller::made_up(), dir }
    }

    /// As [`Self::on`], from `w`'s own worker, which answers each request for files with `answer`.
    pub(super) async fn reading(
        answer: impl Fn(&ReadToolFiles) -> Result<ToolFiles, ApiError> + Send + Sync + 'static,
    ) -> (Self, Arc<Asked>) {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        asked.on(move |request| Some(answer(request)));
        let link = hub.ensure_worker(&"w".into()).await.unwrap().id();
        (Self { from: RunCaller { link, ..RunCaller::made_up() }, ..Self::on(hub, dir) }, asked)
    }

    /// `s` in its own worktree, with a `parser.log` to send.
    pub(super) async fn with_log() -> (Self, Arc<Asked>) {
        Self::reading(|request| {
            assert_eq!((request.session_id.as_str(), request.kind), ("s", ToolFileKind::Required));
            assert_eq!(request.paths, ["parser.log"]);
            let attachment =
                Attachment { id: "log".into(), name: "parser.log".into(), media_type: MediaType::Text, size_bytes: 4 };
            let contents = NewAttachment { attachment, data: AttachmentBytes::new(b"oops".to_vec()) };
            Ok(ToolFiles { files: vec![ToolFile { path: "parser.log".into(), contents }] })
        })
        .await
    }

    pub(super) fn caller<'a>(&'a self, session: &'a Session, key: &str) -> Caller<'a> {
        Caller { hub: &self.hub, session, from: self.from, key: key.into() }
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
        wire::serve(&self.caller(&session, &crate::hub::new_id()), headers, body, None).await
    }

    pub(super) async fn forward(&self, key: &str, headers: Headers, body: &[u8]) -> Value {
        self.forward_from(&"s".into(), self.from, key, headers, body).await
    }

    async fn forward_from(&self, chat: &SessionId, from: RunCaller, key: &str, headers: Headers, body: &[u8]) -> Value {
        let ask = ForwardMcp {
            question_run: None,
            key: key.into(),
            headers,
            body: String::from_utf8(body.to_vec()).unwrap(),
        };
        let session = self.hub.session_get(chat.clone()).await.unwrap();
        let response = wire::answer(&self.hub, &session, from, ask).await;
        assert_eq!(response.status, 200, "{response:?}");
        response.body.unwrap()
    }

    pub(super) async fn call(&self, key: &str, name: &str, args: &Value) -> Value {
        let call = body("tools/call", &json!({"name":name,"arguments":args}));
        let answer = self.forward(key, said(), &call).await;
        answer["result"].clone()
    }

    pub(super) async fn success(&self, key: &str, name: &str, args: &Value) -> Value {
        let result = self.call(key, name, args).await;
        assert_eq!(result["isError"], false, "{result}");
        let record = &result["structuredContent"];
        assert_eq!(result["content"][0]["text"], record.to_string());
        record.clone()
    }

    /// The same database and files, under a new hub no worker has reached yet.
    pub(super) async fn restarted(self) -> Self {
        let Self { hub, dir, .. } = self;
        // A title request can still own the old hub. Finish its chat writes before the new hub
        // opens the same queue, just as a restart does.
        hub.stop_jobs();
        hub.leave_workers().await;
        drop(hub);
        Self::on(hub_in_again(dir.path()), dir)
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

/// A chat with a turn running in a separate workspace.
pub(super) struct Working {
    from: RunCaller,
    pub(super) server: Server,
    pub(super) asked: Arc<Asked>,
    pub(super) id: SessionId,
    pub(super) chat: String,
}

impl Working {
    pub(super) async fn new() -> Self {
        let (server, asked) = Server::with_log().await;
        Self::on(server, asked).await
    }

    pub(super) async fn on(server: Server, asked: Arc<Asked>) -> Self {
        let hub = &server.hub;
        hub.store.add_project(&"second".into(), &"repo-second".into(), "second", "/second", 0).unwrap();
        let workspace = hub.workspace_create("second".into(), None, None, None).await.unwrap();
        let chat = hub.session_create(workspace.id, AgentKind::Claude, Settings::default(), None).await.unwrap();
        let prompt = sends(hub, &chat.id, Prompt::new("work")).await;
        the_agent_says(hub, &asked, &chat.id, [EventBody::PromptTaken { prompt }]).await;
        Self {
            from: RunCaller::for_chat(hub, &chat.id),
            chat: Link::Session(chat.id.clone()).to_string(),
            id: chat.id,
            server,
            asked,
        }
    }

    pub(super) async fn restarted(self) -> Self {
        Self { server: self.server.restarted().await, ..self }
    }

    /// What each prompt sent to `chat` said, and who it was from.
    pub(super) fn prompts(&self, chat: &SessionId) -> Vec<(String, PromptFrom)> {
        let log = self.server.hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap();
        let prompts = log.into_iter().filter_map(|event| {
            let EventBody::UserPrompt { prompt, from, .. } = event.body else { return None };
            Some((prompt.text, from))
        });
        prompts.collect()
    }

    /// The result of a call its own agent makes.
    pub(super) async fn calls_itself(&self, key: &str, name: &str, args: &Value) -> Value {
        let call = body("tools/call", &json!({"name":name,"arguments":args}));
        self.server.forward_from(&self.id, self.from, key, said(), &call).await["result"].clone()
    }

    pub(super) async fn call(&self, key: &str, name: &str, args: &Value) -> Value {
        self.server.call(key, name, args).await
    }

    pub(super) async fn success(&self, key: &str, name: &str, args: &Value) -> Value {
        self.server.success(key, name, args).await
    }
}
