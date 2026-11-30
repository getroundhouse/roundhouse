//! Waiting for room to say something, while more is waiting to be written than a connection is given at once.

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::support::{ToHub, carry, soon, worker};

/// The events are all in line to be written again, and then none is, since the hub says it has them: the line empties
/// with nothing written.
#[tokio::test]
async fn whoever_waits_to_say_something_is_let_through_once_what_was_kept_turns_out_to_have_arrived() {
    let (worker, _from_hub) = worker(2);
    for seq in 0..1100 {
        worker.tell(ToHub::AgentEvent { seq });
    }
    let (ours, workers) = tokio::io::duplex(64 * 1024);
    let _carried = carry(&worker, workers);
    let (reader, mut writer) = tokio::io::split(ours);
    let mut lines = BufReader::new(reader).lines();
    soon(lines.next_line()).await.expect("the worker said hello");

    let saying = tokio::spawn({
        let worker = worker.clone();
        async move { worker.say(ToHub::AgentDelta { text: "a".to_owned() }).await }
    });
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    let waited = !saying.is_finished();
    writer.write_all(b"{\"Hello\":{\"reached\":[2,1100]}}\n").await.expect("the connection is open");
    let said = soon(saying).await.expect("it was said");
    let written = soon(lines.next_line()).await.expect("the connection is open");

    assert!(waited, "more waits to be written than a connection is given at once");
    assert!(said);
    assert_eq!(written.as_deref(), Some("{\"Said\":{\"AgentDelta\":{\"text\":\"a\"}}}"), "and no event again");
    assert_eq!(worker.kept(), 0);
}
