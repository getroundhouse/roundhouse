use std::num::NonZeroU32;
use std::time::Instant;

use protocol::client::reader::{Document, Matches, Part, PartRead, Span};
use protocol::client::transcripts::TranscriptsClient;
use protocol::client_to_hub::INITIAL_READ;

use crate::{Hub, Reply};

impl Hub {
    pub fn read_part(&self, part: Part, range: Span, bytes: NonZeroU32) -> Reply<PartRead> {
        self.schedule_read(|client| async move { TranscriptsClient::new(client).read_part(part, range, bytes).await })
    }

    /// Expand one field. Never combine slices from different versions.
    pub fn read_full_part(&self, part: Part, bytes: u64) -> Reply<String> {
        // Bound the work per exchange even for a document-sized paste.
        const SLICE: u64 = 256 * 1024;
        const BUDGET: NonZeroU32 = NonZeroU32::new(512 * 1024).unwrap();
        self.schedule_read(|client| async move {
            let client = TranscriptsClient::new(client);
            let mut result = String::new();
            while (result.len() as u64) < bytes {
                let start = result.len() as u64;
                let range = Span { start, end: bytes.min(start + SLICE) };
                match client.read_part(part.clone(), range, BUDGET).await? {
                    PartRead::Slice { part: returned, start, text, total_bytes } => {
                        if returned != part
                            || start != range.start
                            || total_bytes != bytes
                            || text.is_empty()
                            || text.len() as u64 > bytes - start
                        {
                            return Err(rrpc::Error::Malformed);
                        }
                        result.push_str(&text);
                    }
                    PartRead::Missing => return Err(rrpc::Error::Expired),
                    PartRead::Changed => return Err(rrpc::Error::Conflict),
                    PartRead::LimitTooSmall => return Err(rrpc::Error::TooLarge),
                }
            }
            Ok(result)
        })
    }

    pub fn find_transcript(&self, document: Document, query: String) -> Reply<Matches> {
        let deadline = Instant::now() + INITIAL_READ;
        self.schedule_read(|client| TranscriptsClient::new(client).find(document, query).until(deadline).snapshot())
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::reader::{Field, ItemId};
    use protocol::client::v7::ClientToHub;
    use protocol::client_to_hub::RPC_TIMEOUT;
    use protocol::model::Seq;

    use super::*;
    use crate::client::queries::{Peer, Query, control_pipe, schedule};
    use crate::{ClientError, Connection};

    fn connect(send: &flume::Sender<Query>) -> Connection {
        let (connection, _) = control_pipe("reader");
        connection.use_client_seven(ClientToHub::client(Peer(send.clone())), schedule).unwrap();
        connection
    }

    fn part() -> Part {
        Part {
            document: Document { chat: "s".into(), child: Some("task".into()) },
            item: ItemId { seq: Seq::FIRST, member: 2 },
            field: Field::Body,
            version: Seq::FIRST,
        }
    }

    #[test]
    fn dropping_the_find_reply_cancels_its_exchange() {
        struct Reader(flume::Sender<(rrpc::Request, flume::Sender<()>)>);

        impl rrpc::Link for Reader {
            fn enqueue(&self, _: rrpc::Request) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
                panic!("unexpected command")
            }

            fn exchange(&self, request: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
                Box::pin(async move {
                    let (send, wait) = flume::bounded(1);
                    self.0.send((request, send)).unwrap();
                    wait.recv_async().await.unwrap();
                    unreachable!()
                })
            }
        }

        let (send, started) = flume::bounded(1);
        let (connection, _) = control_pipe("reader");
        connection
            .use_client_seven(ClientToHub::client(Reader(send)), |mut work| {
                let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
                assert!(work.as_mut().poll(&mut cx).is_pending());
                Ok(Box::new(parking_lot::Mutex::new(work)))
            })
            .unwrap();
        let hub = Hub::caught_up_on(&connection);
        let document = part().document;
        let reply = hub.find_transcript(document.clone(), "signal".into());
        let (request, pending) = started.try_recv().unwrap();
        assert_eq!(request.method.name, "Transcripts.find");
        assert_eq!(request.input, rrpc::encode((document, "signal")).unwrap());
        assert!(!pending.is_disconnected());
        drop(reply);
        assert!(pending.is_disconnected());
    }

    #[test]
    fn passages_stay_on_the_connection_that_requested_them() {
        let (send, requests) = flume::unbounded();
        let connection = connect(&send);
        let hub = Hub::caught_up_on(&connection);
        let next = || requests.recv_timeout(waiting::LIMIT).expect("a transcript request");
        let part = part();
        let bytes = NonZeroU32::new(1024).unwrap();
        let range = Span { start: 40, end: 45 };
        let result = hub.read_part(part.clone(), range, bytes);
        let Query { request, respond } = next();
        assert_eq!(request.method.name, "Transcripts.read_part");
        assert_eq!(request.input, rrpc::encode((&part, range, bytes)).unwrap());
        let replacement = connect(&send);
        hub.carry_on_to(&replacement);
        respond.send(rrpc::encode(PartRead::Missing)).unwrap();
        assert!(matches!(result.wait(), Err(ClientError::Disconnected)));
        assert!(requests.is_empty());
    }

    #[test]
    fn dropping_the_expansion_abandons_its_pending_slice() {
        let (send, requests) = flume::unbounded();
        let hub = Hub::caught_up_on(&connect(&send));
        let result = hub.read_full_part(part(), 1_000_000);
        let first = requests.recv_timeout(waiting::LIMIT).expect("a transcript request");
        assert!(!first.respond.is_disconnected());
        drop(result);
        waiting::thread::wait("the pending slice to be dropped", || first.respond.is_disconnected());
        assert!(requests.is_empty());
    }

    #[test]
    fn a_timed_out_slice_fails_the_whole_read_without_retrying() {
        let (send, requests) = flume::unbounded();
        let hub = Hub::caught_up_on(&connect(&send));
        let result = hub.read_full_part(part(), 1_000_000);
        requests
            .recv_timeout(waiting::LIMIT)
            .expect("a transcript request")
            .respond
            .send(Err(rrpc::Error::Timeout))
            .unwrap();
        assert!(matches!(result.wait(), Err(ClientError::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut));
        assert!(requests.is_empty());
    }

    #[test]
    fn expanding_a_passage_continues_after_the_last_complete_character_and_checks_the_version() {
        let (send, requests) = flume::unbounded();
        let connection = connect(&send);
        let hub = Hub::caught_up_on(&connection);
        let next = || requests.recv_timeout(waiting::LIMIT).expect("a transcript request");
        let part = part();
        let mut text = "a".repeat(256 * 1024 - 1);
        text.push('🌱');
        let split = text.len() as u64;
        let total_bytes = split + 1;
        let result = hub.read_full_part(part.clone(), total_bytes);
        for (start, end, slice) in [(0, 256 * 1024, text.clone()), (split, total_bytes, "b".into())] {
            let Query { request, respond } = next();
            let (read, range, _): (Part, Span, NonZeroU32) = rrpc::decode(&request.input).unwrap();
            assert_eq!(request.method.timeout, Some(RPC_TIMEOUT));
            assert_eq!(request.deadline, None, "each slice gets the full method timeout");
            assert_eq!(read, part);
            assert_eq!(range, Span { start, end });
            respond.send(rrpc::encode(PartRead::Slice { part: read, start, text: slice, total_bytes })).unwrap();
        }
        assert_eq!(result.wait().unwrap(), text + "b");

        let bad = hub.read_full_part(part.clone(), 1);
        let changed = Part { version: Seq::new(2), ..part };
        next()
            .respond
            .send(rrpc::encode(PartRead::Slice { part: changed, start: 0, text: "a".into(), total_bytes: 1 }))
            .unwrap();
        assert!(matches!(bad.wait(), Err(ClientError::Api(e)) if e.code == protocol::client::ErrorCode::Internal));
    }
}
