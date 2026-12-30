use std::future::pending;

use protocol::model::ChatId;
use protocol::worker::executions::{Execution, StopRequest, WorkerEvent};

use crate::ScriptedExecutions;

#[tokio::test]
async fn each_processing_watch_hears_whats_outstanding_even_on_the_same_dial() {
    let worker = ScriptedExecutions::default();
    let link = worker.connect();
    let client = link.client();
    let chat = ChatId::from("s");
    let events = || client.events(chat.clone());
    let idle = WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent()));
    let outstanding = |stop| WorkerEvent::Outstanding { prompt: None, control: None, stop };

    // Hold acknowledgements so a snapshot can still read the reports.
    let first = events().process_with(|_| pending()).watch().await.unwrap();
    worker.publish(&chat, idle.clone());
    let history = events().snapshot().await.unwrap();
    let saved = history.end().unwrap();
    assert_eq!(history.events.into_iter().map(|e| e.value).collect::<Vec<_>>(), [idle, outstanding(false)]);
    let stop = client.stop(chat.clone(), StopRequest::Work).enqueue().unwrap();
    drop(worker.commanded().await);
    stop.await.unwrap();
    drop(first);

    let _second = events().after(saved).process_with(|_| pending()).watch().await.unwrap();
    let history = events().after(saved).snapshot().await.unwrap();
    assert_eq!(history.events.into_iter().map(|e| e.value).collect::<Vec<_>>(), [outstanding(true)]);
}

#[tokio::test]
async fn passive_reads_and_a_watch_with_scripted_reports_add_nothing_to_the_stream() {
    let worker = ScriptedExecutions::default();
    let chat = ChatId::from("s");
    let idle = WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent()));
    let saved = worker.publish(&chat, idle);
    let link = worker.connect();
    let client = link.client();
    let events = || client.events(chat.clone()).after(saved);

    assert!(events().snapshot().await.unwrap().events.is_empty());
    let _reader = events().watch().await.unwrap();
    assert!(events().snapshot().await.unwrap().events.is_empty());

    worker.say_nothing_of_what_it_has();
    let _watch = events().process_with(|_| pending()).watch().await.unwrap();
    assert!(events().snapshot().await.unwrap().events.is_empty());
}
