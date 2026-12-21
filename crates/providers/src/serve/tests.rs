use std::time::Duration;

use async_trait::async_trait;
use protocol::dialing::WorkerTicket;
use protocol::model::InstanceId;
use protocol::provider::InstanceState;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines, WriteHalf};
use tokio::sync::Notify;

use super::*;
use crate::{Capabilities, Feature, Instance, Size, WorkerBuilds, WorkerEnvironment};

/// Tests can hold a start or supply each scan. Killing a worker panics.
#[derive(Default)]
pub(super) struct Fake {
    pub(super) scans: Option<tokio::sync::mpsc::UnboundedSender<tokio::sync::oneshot::Sender<Vec<Instance>>>>,
    pub(super) let_start_go: Notify,
    pub(super) environment: WorkerEnvironment,
}

#[async_trait]
impl Provider for Fake {
    fn name(&self) -> &'static str {
        "fake"
    }

    fn starts_or_stops_within(&self) -> std::time::Duration {
        std::time::Duration::from_secs(1)
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities { targets: vec![], features: vec![Feature::BaseImages] }
    }

    async fn environment(&self) -> Result<WorkerEnvironment, ProviderError> {
        Ok(self.environment)
    }

    async fn create(&self, _: &InstanceId, _: Option<&InstanceId>, _: Option<Size>) -> Result<(), ProviderError> {
        Ok(())
    }

    async fn start(&self, _: &InstanceId, _: &WorkerBuilds, _: Option<&WorkerTicket>) -> Result<(), ProviderError> {
        self.let_start_go.notified().await;
        Ok(())
    }

    async fn end_worker(&self, _: &InstanceId) -> Result<(), ProviderError> {
        Ok(())
    }

    async fn kill_worker(&self, _: &InstanceId) -> Result<(), ProviderError> {
        panic!("a provider with a bug");
    }

    async fn destroy(&self, id: &InstanceId) -> Result<(), ProviderError> {
        Err(ProviderError::NotFound(id.clone()))
    }

    async fn list(&self) -> Result<Vec<Instance>, ProviderError> {
        if let Some(scans) = &self.scans {
            let (tx, rx) = tokio::sync::oneshot::channel();
            scans.send(tx).unwrap();
            return rx.await.map_err(|_| ProviderError::Unsupported("list instances"));
        }
        Ok(vec![Instance {
            instance_id: "i".into(),
            state: InstanceState::Running,
            base_image: false,
            epoch: Some("local:7".into()),
        }])
    }

    async fn worker_state(&self, id: &InstanceId) -> Result<crate::WorkerLiveness, ProviderError> {
        if id.as_str() == "i" {
            return Ok(crate::WorkerLiveness::Gone);
        }
        Err(ProviderError::Unsupported("say whether a worker runs"))
    }

    async fn make_base_image(&self, instance: &InstanceId) -> Result<Option<u64>, ProviderError> {
        match instance.as_str() {
            "measured" => Ok(Some(2048)),
            "unmeasured" => Ok(None),
            _ => Err(ProviderError::Unsupported("make one in a test")),
        }
    }
}

struct Hub {
    writer: WriteHalf<DuplexStream>,
    replies: Lines<BufReader<tokio::io::ReadHalf<DuplexStream>>>,
}

impl Hub {
    async fn send(&mut self, call: Value) {
        self.writer.write_all(format!("{call}\n").as_bytes()).await.unwrap();
    }

    async fn reply(&mut self) -> Value {
        let line = waiting::task::for_signal("a provider reply", self.replies.next_line()).await.unwrap().unwrap();
        serde_json::from_str(&line).unwrap()
    }

    async fn reply_within(&mut self, within: Duration) -> Value {
        let line = tokio::time::timeout(within, self.replies.next_line()).await.unwrap().unwrap().unwrap();
        serde_json::from_str(&line).unwrap()
    }

    async fn hello(&mut self, hub_id: &str) -> Value {
        self.send(json!({"id": 0, "request": {"method": "hello", "protocol_version": 1, "oldest_protocol_version": 1,
            "hub_id": hub_id, "build": "test"}}))
            .await;
        self.reply().await
    }
}

fn serving(provider: Arc<Fake>) -> Hub {
    let (hub_end, provider_end) = tokio::io::duplex(64 * 1024);
    let (reader, writer) = tokio::io::split(provider_end);
    let made: Arc<dyn Provider> = provider;
    tokio::spawn(async move { serve(Box::new(move |_| Ok(made)), "test", reader, writer).await });
    let (reader, writer) = tokio::io::split(hub_end);
    Hub { writer, replies: BufReader::new(reader).lines() }
}

#[tokio::test]
async fn hello_names_the_provider_and_what_it_can_do() {
    let mut hub = serving(Arc::default());
    let reply = hub.hello("h").await;
    assert_eq!(
        reply,
        json!({"frame": "reply", "id": 0, "response": {"result": "hello", "protocol_version": 1, "provider": "fake",
            "build": "test", "capabilities": {"targets": [], "features": ["base_images"]}}})
    );

    let mut on_hub = serving(Arc::new(Fake { environment: WorkerEnvironment::HUB_MACHINE, ..Fake::default() }));
    assert_eq!(
        on_hub.hello("h").await["response"]["environment"],
        json!({"filesystem": "hub", "clones": "persistent"})
    );
}

#[tokio::test]
async fn nothing_is_answered_before_hello() {
    let mut hub = serving(Arc::default());
    hub.send(json!({"id": 1, "request": {"method": "list"}})).await;
    assert_eq!(hub.reply().await["error"]["code"], "version_mismatch");
    hub.send(json!({"id": 2, "request": {"method": "end_worker", "instance_id": 3}})).await;
    assert_eq!(hub.reply().await["error"]["code"], "version_mismatch", "nor is one it can't read");
}

#[tokio::test]
async fn a_hub_that_speaks_none_of_the_providers_versions_is_refused() {
    let mut hub = serving(Arc::default());
    hub.send(json!({"id": 0, "request": {"method": "hello", "protocol_version": 3, "oldest_protocol_version": 2,
        "hub_id": "h", "build": "test"}}))
        .await;
    assert_eq!(hub.reply().await["error"]["code"], "version_mismatch");
}

#[tokio::test]
async fn it_serves_only_the_hub_it_said_hello_to_first() {
    let mut hub = serving(Arc::default());
    hub.hello("h").await;
    assert_eq!(hub.hello("h").await["response"]["result"], "hello", "the same hub can ask again");
    assert_eq!(hub.hello("another").await["error"]["code"], "conflict");
}

#[tokio::test]
async fn answers_carry_the_providers_errors_and_refuse_what_a_newer_hub_asks() {
    let mut hub = serving(Arc::default());
    hub.hello("h").await;
    hub.send(json!({"id": 1, "request": {"method": "destroy", "instance_id": "gone"}})).await;
    assert_eq!(
        hub.reply().await,
        json!({"frame": "reply", "id": 1, "error": {"code": "not_found",
        "message": "instance gone doesn't exist"}})
    );
    hub.send(json!({"id": 2, "request": {"method": "resize", "instance_id": "i"}})).await;
    assert_eq!(hub.reply().await["error"]["code"], "unsupported");
    hub.send(json!({"id": 3, "request": {"method": "make_base_image", "instance_id": "i"}})).await;
    assert_eq!(hub.reply().await["error"]["code"], "unsupported");
}

#[tokio::test]
async fn a_provider_says_whether_a_worker_is_gone_or_that_it_cant() {
    let mut hub = serving(Arc::default());
    hub.hello("h").await;
    hub.send(json!({"id": 1, "request": {"method": "worker_state", "instance_id": "i"}})).await;
    assert_eq!(
        hub.reply().await,
        json!({"frame": "reply", "id": 1, "response": {"result": "worker_state", "state": "gone"}})
    );
    hub.send(json!({"id": 2, "request": {"method": "worker_state", "instance_id": "other"}})).await;
    assert_eq!(hub.reply().await["error"]["code"], "unsupported");
}

#[tokio::test]
async fn a_slow_request_doesnt_hold_up_the_rest() {
    let provider = Arc::new(Fake::default());
    let mut hub = serving(provider.clone());
    hub.hello("h").await;
    hub.send(json!({"id": 1, "request": {"method": "start", "instance_id": "i", "workers": [], "ticket": "t"}})).await;
    hub.send(json!({"id": 2, "request": {"method": "list"}})).await;
    let listed = hub.reply().await;
    assert_eq!(listed["id"], 2);
    assert_eq!(listed["response"]["instances"][0]["state"], "running");
    assert!(listed["response"]["instances"][0].get("epoch").is_none());

    provider.let_start_go.notify_one();
    assert_eq!(hub.reply().await, json!({"frame": "reply", "id": 1, "response": {"result": "ok"}}));
}

#[tokio::test]
async fn it_returns_when_the_hub_goes() {
    let (hub_end, provider_end) = tokio::io::duplex(1024);
    let (reader, writer) = tokio::io::split(provider_end);
    let serving = tokio::spawn(async move {
        let made: Arc<dyn Provider> = Arc::new(Fake::default());
        serve(Box::new(move |_| Ok(made)), "test", reader, writer).await
    });
    drop(hub_end);
    waiting::task::for_signal("serve to return after the hub closes", serving).await.unwrap().unwrap();
}

#[tokio::test]
async fn a_request_whose_answer_panics_is_still_answered() {
    let mut hub = serving(Arc::default());
    hub.hello("h").await;
    hub.send(json!({"id": 1, "request": {"method": "kill_worker", "instance_id": "i"}})).await;
    assert_eq!(hub.reply().await["error"]["code"], "internal");
    hub.send(json!({"id": 2, "request": {"method": "list"}})).await;
    assert_eq!(hub.reply().await["id"], 2, "it goes on serving");
}

#[tokio::test]
async fn a_request_that_doesnt_parse_is_refused_if_it_says_its_id() {
    let mut hub = serving(Arc::default());
    hub.hello("h").await;
    hub.send(json!({"id": 1, "request": {"method": "end_worker", "instance_id": 3}})).await;
    hub.send(json!({"request": {"method": "end_worker"}})).await;
    hub.send(json!({"id": 2, "request": {"method": "list"}})).await;
    let refused = hub.reply().await;
    assert_eq!((&refused["id"], &refused["error"]["code"]), (&json!(1), &json!("unsupported")), "{refused}");
    assert_eq!(hub.reply().await["id"], 2, "one without an ID is passed over");
}

#[tokio::test(start_paused = true)]
async fn a_request_the_provider_never_finishes_is_given_up_on_before_the_hub_would() {
    let mut hub = serving(Arc::default());
    hub.hello("h").await;
    let asked = tokio::time::Instant::now();

    hub.send(json!({"id": 1, "request": {"method": "start", "instance_id": "i", "workers": [], "ticket": "t"}})).await;
    let reply = hub.reply_within(protocol::provider::ANSWERED_WITHIN).await;

    assert_eq!((&reply["id"], &reply["error"]["code"]), (&json!(1), &json!("worker")), "{reply}");
    let waited = asked.elapsed();
    let before_the_hub = protocol::provider::ANSWERED_WITHIN.saturating_sub(Duration::from_mins(1));
    assert!(waited >= before_the_hub && waited < protocol::provider::ANSWERED_WITHIN, "{waited:?}");
}

#[tokio::test]
async fn only_a_hub_asking_for_storage_gets_it_and_only_if_measured() {
    let mut hub = serving(Arc::default());
    hub.hello("h").await;
    let mut call = json!({"id": 1, "request": {"method":"make_base_image", "instance_id":"measured"}});
    hub.send(call.clone()).await;
    assert_eq!(hub.reply().await["response"], json!({"result":"ok"}));
    call["id"] = json!(2);
    call["request"]["report_storage"] = json!(true);
    hub.send(call.clone()).await;
    assert_eq!(hub.reply().await["response"], json!({"result":"image_storage", "allocated_bytes":2048}));
    call["id"] = json!(3);
    call["request"]["instance_id"] = json!("unmeasured");
    hub.send(call).await;
    assert_eq!(hub.reply().await["response"], json!({"result":"ok"}));
}
