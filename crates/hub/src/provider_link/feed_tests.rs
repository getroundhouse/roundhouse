use std::sync::Arc;
use std::time::Duration;

use protocol::client::HubNotice;
use protocol::client::providers::{Configurations, ProvidersClient};
use protocol::model::{ConfiguredProvider, Observation, Observed, ProviderStatus};
use protocol::provider::Feature;
use protocol::provider::machines::GithubCredentials;
use tokio::sync::Notify;

use super::ProgramProvider;
use super::tests::{hello_of_machines, linked, open_once, opening, scripted};
use crate::Timers;
use crate::hub::tests::hub_with_provider;
use crate::hub::{Hub, Notices};

#[tokio::test(start_paused = true)]
async fn a_failed_write_revokes_the_source_even_while_the_provider_keeps_stdout_open() {
    use protocol::provider::{ProviderCall, ProviderFrame, ProviderOutcome, ProviderResponse, Request, WorkerState};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, duplex};

    use super::opening::{Opened, Protocol};

    let (stdin, writer) = duplex(4096);
    let (reader, mut stdout) = duplex(4096);
    let pipes = Opened { reader: Box::new(reader), writer: Box::new(writer), process: None };
    let open = open_once(Protocol::One, pipes);
    let provider = linked("elsewhere", Timers::DEFAULT.provider_hello_within, open);
    let (connection, ()) = tokio::join!(provider.connection(), async {
        let mut input = BufReader::new(stdin).lines();
        let call: ProviderCall = serde_json::from_str(&input.next_line().await.unwrap().unwrap()).unwrap();
        drop(input);
        let mut outcome = hello_of_machines(vec![]);
        let ProviderOutcome::Response(ProviderResponse::Hello(reply)) = &mut outcome else { unreachable!() };
        reply.capabilities.features.push(Feature::ProjectGithub);
        let answer = ProviderFrame::Reply { id: call.id, outcome };
        stdout.write_all(&protocol::frame::encode(&answer).unwrap()).await.unwrap();
    });
    let connection = connection.unwrap();
    assert_eq!(provider.github_credentials(), Some(GithubCredentials::Supplied));

    let request = WorkerState { instance_id: "test".into() }.into_request();
    let send = || tokio::time::timeout(Duration::from_secs(1), connection.call(&request));
    assert!(send().await.is_err());
    assert!(send().await.unwrap().unwrap().is_none());
    assert_eq!(provider.state().borrow().status, ProviderStatus::Connected);
    assert_eq!(provider.github_credentials(), None);
}

async fn next(feed: &mut Notices) -> Arc<HubNotice> {
    waiting::task::until_ok(Duration::from_secs(5), || feed.try_recv()).await
}

async fn status(feed: &mut Notices, expected: ProviderStatus) -> ConfiguredProvider {
    let notice = next(feed).await;
    let HubNotice::Provider(record) = notice.as_ref() else { panic!("{notice:?}") };
    assert_eq!(record.name.as_str(), "elsewhere");
    assert_eq!(record.status, expected);
    record.clone()
}

async fn reconnect(provider: &ProgramProvider, answer: &Notify, feed: &mut Notices, hub: &Hub, target: &str) {
    let (hello, ()) = tokio::join!(provider.say_hello(), async {
        status(feed, ProviderStatus::Connecting).await;
        answer.notify_one();
    });
    hello.unwrap();
    let notice = next(feed).await;
    let HubNotice::Observation(observation) = notice.as_ref() else { panic!("{notice:?}") };
    let Observation::ProviderDeclared { name, declaration: Observed::Current { value }, .. } = observation else {
        panic!("{observation:?}");
    };
    assert_eq!(name.as_str(), "elsewhere");
    assert_eq!(value.capabilities.targets, [target.into()]);
    let info = value.info.as_ref().unwrap();
    assert_eq!(info.first.value, target);
    assert_eq!(info.second.as_ref().unwrap().value, "west");
    assert!(value.capabilities.has(Feature::Snapshots));
    assert_eq!(value.environment, protocol::provider::WorkerEnvironment::default());

    let connected = status(feed, ProviderStatus::Connected).await;
    let listed = hub.records_list().await.unwrap();
    assert!(listed.providers.contains(&connected));
    assert!(listed.observations.contains(observation));
    assert!(listed.rev >= connected.rev && listed.rev >= observation.rev());
}

async fn configurations(hub: &Arc<Hub>) -> Configurations {
    let client = ProvidersClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    client.configurations().snapshot().await.unwrap()
}

#[tokio::test]
async fn the_feed_reports_a_failed_hello_then_each_connection_and_what_its_provider_declares() {
    use protocol::provider::{ProviderDetail, ProviderInfo, ProviderOutcome, ProviderResponse};

    let dir = tempfile::tempdir().unwrap();
    let disconnect = Arc::new(Notify::new());
    let answer = Arc::new(Notify::new());
    let (drop_link, reply) = (disconnect.clone(), answer.clone());
    let open = opening(Arc::default(), move |attempt, stream| {
        let (drop_link, reply) = (drop_link.clone(), reply.clone());
        async move {
            if attempt == 0 {
                return;
            }
            reply.notified().await;
            let target = if attempt == 1 { "one" } else { "two" };
            let mut hello = hello_of_machines(vec![target.into()]);
            let ProviderOutcome::Response(ProviderResponse::Hello(reply)) = &mut hello else { unreachable!() };
            reply.capabilities.features.push(if attempt == 1 { Feature::ProjectGithub } else { Feature::Unknown });
            reply.info = Some(Box::new(ProviderInfo {
                first: ProviderDetail { label: "Host".into(), value: target.into() },
                second: Some(ProviderDetail { label: "Region".into(), value: "west".into() }),
            }));
            tokio::select! {
                () = scripted(stream, vec![Some(hello)], Arc::default()) => (),
                () = drop_link.notified() => (),
            }
        }
    });
    let provider = Arc::new(linked("elsewhere", Timers::DEFAULT.provider_hello_within, open));
    let hub = Arc::new(hub_with_provider(dir.path(), provider.clone()));
    hub.publish_providers().await;
    let mut feed = hub.subscribe_feed();
    let initial = hub.records_list().await.unwrap();
    assert!(initial.providers.iter().any(|p| p.name.as_str() == "elsewhere" && p.status == ProviderStatus::Connecting));
    assert!(provider.say_hello().await.is_err());
    status(&mut feed, ProviderStatus::Failed).await;
    assert!(
        !hub.records_list()
            .await
            .unwrap()
            .observations
            .iter()
            .any(|o| matches!(o, Observation::ProviderDeclared {name, ..} if name.as_str() == "elsewhere"))
    );

    reconnect(&provider, &answer, &mut feed, &hub, "one").await;
    assert_eq!(provider.github_credentials(), Some(GithubCredentials::Supplied));
    disconnect.notify_one();
    let stale = next(&mut feed).await;
    assert!(matches!(stale.as_ref(), HubNotice::Observation(Observation::ProviderDeclared {
        declaration: Observed::AsOf {value, ..}, ..
    }) if value.info.as_ref().unwrap().first.value=="one" && value.capabilities.targets == [protocol::model::WorkerTarget::from("one")]));
    let offline = status(&mut feed, ProviderStatus::Disconnected).await;
    let list = configurations(&hub).await;
    assert!(list.items.contains(&offline));
    assert!(list.has_separate_filesystem());
    assert_eq!(list.display[&offline.name].project_github, Some(true));
    assert_eq!(provider.github_credentials(), None);

    reconnect(&provider, &answer, &mut feed, &hub, "two").await;
    let list = configurations(&hub).await;
    assert_eq!(list.display[&offline.name].project_github, Some(false));
    assert_eq!(list.info(&offline.name).unwrap().first.value, "two");
    assert_eq!(provider.github_credentials(), None);
}
