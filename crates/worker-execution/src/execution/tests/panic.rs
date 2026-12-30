#![cfg(test)]
use protocol::worker::executions::WorkerEvent;
use serde_json::json;
use tokio::sync::oneshot;

use super::harness::{Chat, accepted, started};
use crate::execution::lane::Lane;
use crate::execution::{ExecutionOwner, Fact, Launch, NotAdmitted};

#[tokio::test]
async fn a_failed_execution_refuses_commands_on_current_and_new_connections() {
    let chat = Chat::new(&json!([])).await;
    let mut delivery = chat.delivery("a", 1);
    let Launch { run, selection, .. } = delivery.launch.launch;
    delivery.launch.launch = Launch::new(run, selection, |_, _, _| Box::pin(async { panic!("launch fault") }));
    chat.hub.deliver(delivery).unwrap();
    assert!(waiting::task::for_signal("failure", chat.execution.ended()).await.is_err());
    let old = chat.hub.stop();
    let new = chat.execution.connect().stop();
    assert_eq!((old, new), (Err(NotAdmitted::Closed), Err(NotAdmitted::Closed)));
    assert_eq!(chat.execution.close().await, Err("the execution failed before it saw its agent exit".to_owned()));
}

#[tokio::test]
async fn a_failed_execution_ends_its_cli_even_while_an_adapter_handle_is_held() {
    let chat = Chat::new(&json!([{"on":"turn/start","actions":[accepted("one"),started("one")]}])).await;
    let (tx, rx) = oneshot::channel();
    let mut delivery = chat.delivery("a", 1);
    let launch = delivery.launch.launch;
    delivery.launch.launch = Launch::new(launch.run, launch.selection.clone(), move |output, gone, turn| {
        Box::pin(async move {
            let process = launch.start(output, gone, turn).await?;
            let _ = tx.send((process.clone(), process.cli().unwrap().record));
            Ok(process)
        })
    });
    let execution = ExecutionOwner::start(Lane::new(), |fact, _| {
        if matches!(fact, Fact::Event(WorkerEvent::PromptAccepted { .. })) {
            panic!("report fault")
        }
        false
    });
    let hub = execution.connect();
    hub.deliver(delivery).unwrap();
    let (held, record) = waiting::task::for_signal("CLI handle", rx).await.unwrap();
    assert!(waiting::task::for_signal("failure", execution.ended()).await.is_err());
    waiting::task::wait("the process to exit despite a retained handle", || !record.is_running()).await;
    drop(held);
}
