#![cfg(test)]
use protocol::worker::sessions::WorkerEvent;
use serde_json::json;
use tokio::sync::oneshot;

use super::harness::{Chat, accepted, started};
use crate::session::lane::Lane;
use crate::session::{Fact, Launch, NotAdmitted, Session};

#[tokio::test]
async fn a_failed_session_refuses_commands_on_current_and_new_connections() {
    let chat = Chat::new(&json!([])).await;
    let mut delivery = chat.delivery("a", 1);
    let Launch { run, selection, .. } = delivery.launch.launch;
    delivery.launch.launch = Launch::new(run, selection, |_, _| Box::pin(async { panic!("launch fault") }));
    chat.hub.deliver(delivery).unwrap();
    assert!(waiting::task::for_signal("failure", chat.session.ended()).await.is_err());
    let old = chat.hub.stop();
    let new = chat.session.connect().stop();
    assert_eq!((old, new), (Err(NotAdmitted::Closed), Err(NotAdmitted::Closed)));
    assert_eq!(chat.session.close().await, Err("the session failed before it saw its agent exit".to_owned()));
}

#[tokio::test]
async fn a_failed_session_ends_its_cli_even_while_an_adapter_handle_is_held() {
    let chat = Chat::new(&json!([{"on":"turn/start","actions":[accepted("one"),started("one")]}])).await;
    let (tx, rx) = oneshot::channel();
    let mut delivery = chat.delivery("a", 1);
    let launch = delivery.launch.launch;
    delivery.launch.launch = Launch::new(launch.run, launch.selection.clone(), move |output, gone| {
        Box::pin(async move {
            let process = launch.start(output, gone).await?;
            let _ = tx.send((process.clone(), process.cli().unwrap().record));
            Ok(process)
        })
    });
    let session = Session::start(Lane::new(), |fact, _| {
        if matches!(fact, Fact::Event(WorkerEvent::PromptAccepted { .. })) {
            panic!("report fault")
        }
        false
    });
    let hub = session.connect();
    hub.deliver(delivery).unwrap();
    let (held, record) = waiting::task::for_signal("CLI handle", rx).await.unwrap();
    assert!(waiting::task::for_signal("failure", session.ended()).await.is_err());
    waiting::task::wait("the process to exit despite a retained handle", || !record.is_running()).await;
    drop(held);
}
