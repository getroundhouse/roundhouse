use std::sync::Arc;

use parking_lot::Mutex;
use protocol::Build;
use providers::{Provider, WorkerBuilds};
use serde_json::Value;

use super::ProgramProvider;
use super::tests::{a_ticket, hello_of_machines, ok, opening, scripted};
use crate::Timers;
use crate::published_workers::tests::{ARCHIVE, ARM, published_for_linux_on_arm64};

/// The provider has said nothing yet, so the start is what has it say which machines it makes.
#[tokio::test]
async fn a_start_names_the_worker_the_hubs_release_published_for_the_providers_machines() {
    let (server, published) = published_for_linux_on_arm64();
    let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
    let heard = asked.clone();
    let open = opening(Arc::default(), move |_, stdio| {
        scripted(stdio, vec![Some(hello_of_machines(vec![ARM.into()])), Some(ok())], heard.clone())
    });
    let hello_within = Timers::DEFAULT.provider_hello_within;
    let provider =
        ProgramProvider::new("elsewhere".into(), "h".into(), Build::UNSTAMPED, hello_within, open, Arc::new(published));

    provider.start(&"i".into(), &WorkerBuilds::default(), Some(&a_ticket())).await.unwrap();

    let asked = asked.lock();
    let start = asked.iter().find(|request| request["method"] == "start").unwrap();
    assert_eq!(start["workers"], serde_json::json!([]));
    assert_eq!(start["published_workers"][0]["target"], ARM);
    assert_eq!(start["published_workers"][0]["url"], format!("{}/{ARCHIVE}", server.base));
}
