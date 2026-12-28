use std::path::Path;
use std::sync::Arc;

use protocol::client::tool_servers::ToolServerAdd;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ToolServerAuthGiven, ToolServerKey};
use protocol::worker::ToolServersSet;
use test_worker::WorkerAnswer;

use super::super::Servers;
use super::support::Linked;
use crate::store::tests::open_in;
use crate::tool_servers::ToolServers;
use crate::tool_servers::tests::{add_to_project, named};

const LINEAR: &str = "https://linear.example.com/mcp";
const DOCS: &str = "https://docs.example.com/mcp";

/// With projects `r` and `r2`.
fn servers_in(dir: &Path) -> ToolServers {
    let store = Arc::new(open_in(dir));
    for project in ["r", "r2"] {
        let (repository, path) = (format!("repo-{project}"), format!("/{project}"));
        store.add_project(&project.into(), &repository.as_str().into(), project, &path, 0).unwrap();
    }
    ToolServers::new(store, dir)
}

fn server(id: &str, name: &str, url: &str, auth: ToolServerAuthGiven) -> ToolServerAdd {
    ToolServerAdd { id: id.into(), name: name.into(), url: url.into(), auth }
}

fn a_key() -> ToolServerAuthGiven {
    ToolServerAuthGiven::Key { header: "Authorization".into(), key: ToolServerKey::new("Bearer made-up") }
}

/// The name agents are given a server by, what the person calls it, its address, and the header each request carries.
type Spelled = (String, String, String, Option<(String, String)>);

fn spelled(set: &ToolServersSet) -> Vec<Spelled> {
    let spelled = set.servers.iter().map(|server| {
        let carried = server.header.as_ref().map(|h| (h.name.as_str().to_owned(), h.value.as_str().to_owned()));
        (server.name.as_str().to_owned(), server.label.as_str().to_owned(), server.url.as_str().to_owned(), carried)
    });
    spelled.collect()
}

#[tokio::test]
async fn a_worker_is_sent_the_whole_set_of_its_project_as_a_server_is_added_renamed_and_removed() {
    let linked = Linked::new().await;
    let before = linked.asked::<ToolServersSet>().len();
    let dir = tempfile::tempdir().unwrap();
    let servers = servers_in(dir.path());
    linked.follow(Servers::new(servers.sent(), "r".into()));
    let mut had = linked.link.tool_servers();
    let sent = || linked.asked::<ToolServersSet>().split_off(before);
    let changes: [&dyn Fn(); 4] = [
        &|| drop(add_to_project(&servers, "r", server("k", "Linear (Northwind)", LINEAR, a_key())).unwrap()),
        &|| drop(servers.add(server("n", "Docs", DOCS, ToolServerAuthGiven::Neither)).unwrap()),
        &|| drop(servers.edit(named("n", "Sentry")).unwrap()),
        &|| drop(servers.remove(&"k".into()).unwrap()),
    ];

    // Each once the last has arrived, since a worker is sent only the newest set.
    for (at, change) in changes.iter().enumerate() {
        change();
        waiting::task::until(waiting::LIMIT, "the worker to be sent a change", || sent().len() > at).await;
    }

    let of = |name: &str, label: &str, url: &str, key: Option<(&str, &str)>| {
        (name.to_owned(), label.to_owned(), url.to_owned(), key.map(|(name, value)| (name.into(), value.into())))
    };
    let linear = || of("Linear_Northwind", "Linear (Northwind)", LINEAR, Some(("Authorization", "Bearer made-up")));
    let expected = [
        vec![linear()],
        vec![of("Docs", "Docs", DOCS, None), linear()],
        vec![linear(), of("Sentry", "Sentry", DOCS, None)],
        vec![of("Sentry", "Sentry", DOCS, None)],
    ];
    assert_eq!(sent().iter().map(spelled).collect::<Vec<_>>(), expected);
    let applied = servers.sent().borrow().to(&"r".into()).1;
    waiting::task::for_signal("the link never had them", had.wait_for(|had| *had == applied)).await.unwrap();
    let elsewhere = servers.sent().borrow().to(&"r2".into()).0;
    assert_eq!(elsewhere.servers.len(), 1, "a project's own server goes to its workers alone");
}

/// It's ended then, so it can't go on with a server that was removed.
#[tokio::test]
async fn following_ends_once_a_worker_fails_a_set_and_the_link_never_counts_it_as_had() {
    let linked = Linked::new().await;
    linked
        .worker
        .on(|_: &ToolServersSet| Some(WorkerAnswer::Now(Err(ApiError::new(ErrorCode::Internal, "made-up trouble")))));
    let dir = tempfile::tempdir().unwrap();
    let servers = servers_in(dir.path());
    let had = linked.link.tool_servers().borrow().clone();
    let following = linked.follow(Servers::new(servers.sent(), "r".into()));

    servers.add(server("k", "Linear", LINEAR, a_key())).unwrap();

    let failed = waiting::task::for_signal("it went on following", following).await.unwrap();
    assert!(failed.message.contains("made-up trouble"), "{}", failed.message);
    assert_eq!(*linked.link.tool_servers().borrow(), had);
}
