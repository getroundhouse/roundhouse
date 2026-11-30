//! What a link does with a message this build can't read, as one from a newer build is: it's given with why, and what
//! it answers ends.

use link::{Arrived, Failed};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::support::{SetupLog, ToHub, carry, hub, soon, worker};

#[tokio::test]
async fn a_request_this_build_cant_read_is_given_with_why_and_can_be_refused() {
    let (worker, mut from_hub) = worker(2);
    let (ours, workers) = tokio::io::duplex(64 * 1024);
    let _carried = carry(&worker, workers);
    let (reader, mut writer) = tokio::io::split(ours);
    let mut lines = BufReader::new(reader).lines();

    let from_a_newer_hub = "{\"Hello\":{\"reached\":null}}\n{\"Call\":{\"id\":1,\"message\":{\"ReadTheFuture\":1}}}\n";
    writer.write_all(from_a_newer_hub.as_bytes()).await.expect("the connection is open");
    let Some(Arrived::Read(Err(why), replying)) = soon(from_hub.next()).await else { panic!("the read arrived") };
    replying.answer(ToHub::Unsupported);
    let hello = soon(lines.next_line()).await.expect("the connection is open");
    let refused = soon(lines.next_line()).await.expect("the connection is open");

    assert!(why.0.contains("ReadTheFuture"), "{why:?}");
    assert_eq!(hello.as_deref(), Some("{\"Hello\":{\"reached\":null}}"));
    assert_eq!(refused.as_deref(), Some("{\"Reply\":{\"id\":1,\"message\":\"Unsupported\"}}"));
}

#[tokio::test]
async fn a_reply_this_build_cant_read_ends_the_read_it_answers() {
    let (hub, _from_worker) = hub(1);
    let (ours, hubs) = tokio::io::duplex(64 * 1024);
    let _carried = carry(&hub, hubs);
    let (reader, mut writer) = tokio::io::split(ours);
    let mut lines = BufReader::new(reader).lines();
    writer.write_all(b"{\"Hello\":{\"reached\":null}}\n").await.expect("the connection is open");
    soon(lines.next_line()).await.expect("the hub said hello");

    let reading = tokio::spawn(async move { hub.read(SetupLog { path: "/work" }).await });
    soon(lines.next_line()).await.expect("the hub asked");
    let from_a_newer_worker = "{\"Reply\":{\"id\":1,\"message\":{\"SetupLogInColour\":1}}}\n";
    writer.write_all(from_a_newer_worker.as_bytes()).await.expect("the connection is open");

    let Err(Failed::Unread(why)) = soon(reading).await.expect("the read ended") else { panic!("it couldn't be read") };
    assert!(why.0.contains("SetupLogInColour"), "{why:?}");
}
