use protocol::client::chats::ChatRefusal;
use protocol::client::reader::{Document, Writing};
use protocol::client::v7::ClientToHub;
use protocol::client::window::{Change, Delta, ReaderId, Snapshot, Window};
use protocol::event::{ChatEvent, ContentBlock, EventBody, TurnOutcome};
use protocol::fixtures::{event, turn_ended};
use protocol::model::{ChatId, Ending, InteractionMode, MessageId, Place, ReplyPlace, Seq, SpokenThrough};
use protocol::tail::{BlockKind, Tail, TailBlock, TailMessage};
use rrpc::{Delivery, Error, Incoming, Opening, Pending, Request, Task};

use super::voice::FakeVoice;
use crate::Hub;
use crate::client::Reply;
use crate::client::queries::{control_pipe, schedule};
use crate::conversation::{Do, FromVoice, Reading, ReadingOut, ToVoice, VoiceText};
use crate::transcript_log::TranscriptLog;

fn said(seq: u64, message: &str, words: &str) -> ChatEvent {
    said_in_block(seq, message, None, words)
}

fn said_in_block(seq: u64, message: &str, first_index: Option<u32>, words: &str) -> ChatEvent {
    let blocks = vec![ContentBlock::text(words)];
    let body =
        EventBody::Assistant { message_id: Some(message.into()), subagent: None, model: None, blocks, first_index };
    ChatEvent { interaction: InteractionMode::Conversation, ..event(Seq::new(seq), body) }
}

pub(super) fn streaming(message: &str, words: &str) -> Tail {
    let block = TailBlock { thinking_form: None, index: 0, kind: BlockKind::Text, tool_name: None, text: words.into() };
    let message = TailMessage { run: None, message_id: message.into(), subagent: None, blocks: vec![block] };
    Tail { messages: vec![message], ..Tail::default() }
}

#[test]
fn a_reconnect_reads_the_saved_reply_before_the_new_tail_and_only_once() {
    let mut reading = Reading::from(&Tail::default());
    let mut log = TranscriptLog::default();
    let writing = Some(Writing::new(streaming("next", "Second")));
    log.opening(writing.clone(), Seq::FIRST);
    assert!(reading.changed(&log, &[]).is_empty());

    let mut saved = TranscriptLog::default();
    saved.apply_event(said(1, "first", "First."));
    let newest = saved.loaded_items().iter().map(|i| (**i).clone()).collect();
    let document = Document { chat: "s".into(), child: None };
    let delta = Delta {
        through: Seq::FIRST,
        window: Window::LATEST,
        change: Change::Replace { newest, writing, complete: true, groups: vec![] },
        generation: 0,
        last: Place::FIRST,
        earlier: false,
        later: false,
        waiting: None,
    };
    log.deliver(&document, delta).unwrap();
    assert_eq!(
        reading.changed(&log, &[]),
        [
            Do::Voice(ToVoice::Say { text: VoiceText(1), at: 0, more: "First.".into() }),
            Do::Voice(ToVoice::End(VoiceText(1))),
            Do::Voice(ToVoice::Say { text: VoiceText(2), at: 0, more: "Second".into() }),
        ]
    );
    assert!(reading.changed(&log, &[]).is_empty());
}

#[derive(Debug, PartialEq, Eq)]
enum Told {
    Speaking(SpokenThrough),
    Heard(String, Ending),
    End,
}

struct Stream(Option<Delta>);

impl Incoming for Stream {
    fn ready(&self) -> bool {
        true
    }

    fn next(&mut self) -> Task<'_, Delivery> {
        Box::pin(async move {
            let Some(delta) = self.0.take() else { return std::future::pending().await };
            let through = delta.through.get();
            Ok(Delivery::Value(rrpc::encode(delta)?, through))
        })
    }
}

struct Peer {
    tell: flume::Sender<Told>,
    disconnect: bool,
}

impl rrpc::Link for Peer {
    fn enqueue(&self, request: Request) -> rrpc::Result<Pending<Vec<u8>>> {
        let told = match request.method.name {
            "Voice.speaking" => {
                let (_, through): (ChatId, SpokenThrough) = rrpc::decode(&request.input)?;
                Told::Speaking(through)
            }
            "Voice.heard" => {
                let (_, message, ending): (ChatId, MessageId, Ending) = rrpc::decode(&request.input)?;
                Told::Heard(message.to_string(), ending)
            }
            "Voice.end" => Told::End,
            other => panic!("unexpected command {other}"),
        };
        let answer = if self.disconnect {
            Err(Error::Disconnected)
        } else if told == Told::End {
            Err(Error::Unsupported)
        } else {
            rrpc::encode(Ok::<_, ChatRefusal>(()))
        };
        let _ = self.tell.send(told);
        Ok(Pending::new(std::time::Instant::now() + request.method.timeout.unwrap(), Box::pin(async move { answer })))
    }

    fn exchange(&self, request: Request) -> Task<'_, Opening> {
        Box::pin(async move {
            if request.method.name != "Transcripts.follow" {
                return Err(Error::Unsupported);
            }
            let (document, window): (Document, Window) = rrpc::decode(&request.input)?;
            assert_eq!(document, Document { chat: "s".into(), child: None });
            assert_eq!(window, Window::LATEST);
            let mut log = TranscriptLog::default();
            log.apply_event(said_in_block(1, "m0", Some(0), "Before."));
            log.apply_event(said_in_block(2, "m0", Some(1), "More of it."));
            log.apply_event(said(3, "m1", "Half of it."));
            log.apply_event(said(4, "m2", "Yes."));
            log.apply_event(event(Seq::new(5), turn_ended(TurnOutcome::Success)));
            let newest = log.loaded_items().iter().map(|i| (**i).clone()).collect();
            let change = Change::Replace { newest, writing: None, complete: true, groups: vec![] };
            let delta = Delta {
                through: Seq::new(5),
                window,
                change,
                generation: 0,
                last: Place::new(5),
                earlier: false,
                later: false,
                waiting: None,
            };
            let writing = Some(Writing::new(streaming("m1", "Half")));
            let first = Snapshot { reader: ReaderId(1), through: Seq::FIRST, writing };
            Ok(Opening::Accepted {
                initial: rrpc::encode(first)?,
                through: 1,
                next: Some(Box::new(Stream(Some(delta)))),
            })
        })
    }
}

fn hub(disconnect: bool) -> (crate::Connection, flume::Receiver<Told>) {
    let (tell, told) = flume::unbounded();
    let (client, _) = control_pipe("phone");
    client.use_client_seven(ClientToHub::client(Peer { tell, disconnect }), schedule).unwrap();
    (client, told)
}

fn reading_out(
    client: &crate::Connection,
) -> (Hub, ReadingOut, flume::Receiver<ToVoice>, flume::Sender<FromVoice>, flume::Receiver<()>) {
    let (given, voice_was_given) = flume::unbounded();
    let (say, says) = flume::unbounded();
    let (tell, changed) = flume::bounded(1);
    let hub = Hub::caught_up_on(client);
    let reading = ReadingOut::start(&hub, &"s".into(), FakeVoice { given, says }, tell);
    (hub, reading, voice_was_given, say, changed)
}

#[test]
fn only_what_comes_after_the_tail_is_read_and_the_hub_is_told_in_order() {
    let (client, told) = hub(false);
    let (hub, reading, voice_was_given, say, _changed) = reading_out(&client);

    let text = VoiceText(1);
    assert_eq!(voice_was_given.recv_timeout(waiting::LIMIT), Ok(ToVoice::Say { text, at: 0, more: "Yes.".into() }));
    assert_eq!(voice_was_given.recv_timeout(waiting::LIMIT), Ok(ToVoice::End(text)));
    assert_eq!(told.recv_timeout(waiting::LIMIT), Ok(Told::Heard("m1".into(), Ending::NotReadOut)));

    say.send(FromVoice::Heard { text, through: 4 }).unwrap();
    say.send(FromVoice::Finished(text)).unwrap();
    let through = SpokenThrough { message: "m2".into(), through: ReplyPlace { block: 0, through: 4 } };
    assert_eq!(told.recv_timeout(waiting::LIMIT), Ok(Told::Speaking(through)));
    assert_eq!(told.recv_timeout(waiting::LIMIT), Ok(Told::Heard("m2".into(), Ending::ToTheEnd)));

    reading.talk();
    drop(reading);
    assert_eq!(voice_was_given.recv_timeout(waiting::LIMIT), Ok(ToVoice::Stop), "dropping it stops the voice");
    waiting::thread::wait("reading-out hub teller to finish", || hub.alone());
    assert!(told.is_empty(), "nothing of m0, said before: {:?}", told.try_iter().collect::<Vec<_>>());
}

#[test]
fn leaving_tells_the_hub_how_the_reply_ended_before_the_mode_ends() {
    let (client, told) = hub(false);
    let (hub, reading, voice_was_given, say, changed) = reading_out(&client);
    let text = VoiceText(1);
    voice_was_given.recv_timeout(waiting::LIMIT).unwrap();
    voice_was_given.recv_timeout(waiting::LIMIT).unwrap();
    told.recv_timeout(waiting::LIMIT).unwrap();
    say.send(FromVoice::Heard { text, through: 2 }).unwrap();
    told.recv_timeout(waiting::LIMIT).unwrap();
    changed.recv_timeout(waiting::LIMIT).unwrap();
    assert!(reading.reading_a_reply());

    let (answer, ending) = Reply::channel();
    reading.leave(hub.line_up(&"s".into()), answer);
    assert_eq!(voice_was_given.recv_timeout(waiting::LIMIT), Ok(ToVoice::Stop));
    say.send(FromVoice::Stopped { cut: Some((text, 2)), never_started: Vec::new() }).unwrap();
    let stopped = Ending::Stopped { through: ReplyPlace { block: 0, through: 2 } };
    assert_eq!(told.recv_timeout(waiting::LIMIT), Ok(Told::Heard("m2".into(), stopped)));
    assert_eq!(told.recv_timeout(waiting::LIMIT), Ok(Told::End));
    assert!(ending.wait().is_err_and(|e| e.is_unsupported()), "this hub refuses it");
}

#[test]
fn how_a_reply_ended_is_told_again_on_a_new_connection() {
    let (first, sent) = hub(true);
    let (next, told) = hub(false);
    let (hub, _reading, voice_was_given, say, _changed) = reading_out(&first);
    let text = VoiceText(1);
    voice_was_given.recv_timeout(waiting::LIMIT).unwrap();
    voice_was_given.recv_timeout(waiting::LIMIT).unwrap();
    say.send(FromVoice::Finished(text)).unwrap();
    let missed = Told::Heard("m1".into(), Ending::NotReadOut);
    assert_eq!(sent.recv_timeout(waiting::LIMIT), Ok(missed));

    hub.carry_on_to(&next);

    assert_eq!(told.recv_timeout(waiting::LIMIT), Ok(Told::Heard("m1".into(), Ending::NotReadOut)));
    assert_eq!(told.recv_timeout(waiting::LIMIT), Ok(Told::Heard("m2".into(), Ending::ToTheEnd)));
}
