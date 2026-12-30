use protocol::client::chats::ChatRefusal;
use protocol::client::v7::ClientToHub;
use protocol::client::voice::VoiceChat;

use super::voice::FakeVoice;
use crate::client::queries::{Answering, schedule};
use crate::conversation::{Conversation, FromVoice};
use crate::stand_in_hub::{Does, StandIn};
use crate::{Connection, Hub, Introduction};

/// A conversation in a chat whose record says it's on this device, and a hub that says on `ended` each time it's asked
/// to end the mode. Reading out stops once the connection or `_say` is dropped, so a test keeps both.
struct Here {
    connection: Connection,
    hub: Hub,
    chat: VoiceChat,
    conversation: Conversation,
    ended: flume::Receiver<()>,
    changed: flume::Sender<()>,
    _say: flume::Sender<FromVoice>,
}

type Answer = rrpc::Result<std::result::Result<(), ChatRefusal>>;

fn here() -> Here {
    here_where_ending_does(|| Ok(Ok::<_, ChatRefusal>(())))
}

fn here_where_ending_does(does: impl Fn() -> Answer + Send + Sync + 'static) -> Here {
    let chat = VoiceChat { id: "s".into(), device: "mac".into(), closed: false };
    let (tell, ended) = flume::unbounded();
    let (connection, _) = StandIn::default()
        .dialed_as("mac")
        .connect_pipe(Introduction::on("desktop", "Mac"), |_| Does::Nothing)
        .unwrap();
    let peer = Answering(move |request: rrpc::Request| {
        assert_eq!(request.method.name, "Voice.end");
        tell.send(()).unwrap();
        rrpc::encode(does()?)
    });
    connection.use_client_seven(ClientToHub::client(peer), schedule).unwrap();
    let hub = Hub::caught_up_on(&connection);
    let (given, _) = flume::unbounded();
    let (say, says) = flume::unbounded();
    let (changed, _) = flume::bounded(1);
    let mut conversation = Conversation::new(chat.id.clone());
    conversation.follow(&hub, &chat, || FakeVoice { given, says }, &changed);
    Here { connection, hub, chat, conversation, ended, changed, _say: say }
}

#[test]
fn closing_an_unseen_chat_ends_the_conversation_once_on_its_speaking_device() {
    let Here { hub, mut chat, mut conversation, ended, changed, _say, .. } = here();
    chat.closed = true;
    for _ in 0..2 {
        conversation.follow(&hub, &chat, || -> FakeVoice { unreachable!() }, &changed);
        assert!(!conversation.is_here());
    }
    ended.recv_timeout(waiting::LIMIT).unwrap();
    assert!(ended.is_empty());
}

/// The person talks, and asks twice to end the mode before what they said is sent, while a record of the chat closing
/// comes. Their prompt is in the chat's line before they let go, and the hub is asked to end the mode only once it has
/// been answered, once for each time it was asked.
#[test]
fn an_end_asked_while_the_person_talks_waits_until_what_they_said_has_been_answered() {
    let Here { connection, hub, chat, mut conversation, ended, changed, _say } = here();

    conversation.talk();
    let first = conversation.end(&hub);
    let closed = VoiceChat { closed: true, ..chat.clone() };
    conversation.follow(&hub, &closed, || -> FakeVoice { unreachable!("it's read out already") }, &changed);
    let second = conversation.end(&hub);
    hub.commands().finished().recv_timeout(waiting::LIMIT).expect("unexpected command in flight while talking");
    assert!(ended.is_empty(), "the mode ended before what was said was sent");
    assert!(conversation.is_here(), "it's still here to hear them let go");
    let said = connection.line_up(&chat.id);
    conversation.let_go(&hub, true);
    waiting::thread::wait("both ends to queue behind the prompt or send early", || {
        connection.line_waiters(&chat.id) == 2 || !ended.is_empty()
    });
    assert!(ended.is_empty(), "the mode ended before what was said was answered");
    drop(said);

    for _ in 0..2 {
        ended.recv_timeout(waiting::LIMIT).expect("the mode never ended");
    }
    assert!(first.wait().is_ok() && second.wait().is_ok());
    hub.commands().finished().recv_timeout(waiting::LIMIT).expect("an extra end stayed in flight");
    assert!(ended.is_empty(), "closing the chat asked again");
}

#[test]
fn an_end_asked_while_the_person_talks_goes_once_what_they_said_settles_to_nothing() {
    let Here { connection: _connection, hub, mut conversation, ended, _say, .. } = here();
    conversation.talk();
    let ending = conversation.end(&hub);

    conversation.let_go(&hub, false);

    ended.recv_timeout(waiting::LIMIT).expect("the mode never ended");
    assert!(ending.wait().is_ok());
}

/// However the hub answers the end, a prompt written after it waits for that answer, so the client has heard whether
/// the mode is off before the hub has the prompt, and then gets its turn. A conversation reading out ends the mode once
/// the voice has stopped, and one that isn't, as before the chat's record has come, calls the hub straight away.
#[test]
fn a_prompt_written_after_the_end_waits_until_the_hub_has_answered_it() {
    type Case = (&'static str, fn() -> Answer, bool);
    let answers: [Case; 3] = [
        ("ends it", || Ok(Ok::<_, ChatRefusal>(())), true),
        ("refuses", || Ok(Err(ChatRefusal::Conflict("already off".into()))), false),
        ("hangs up", || Err(rrpc::Error::Disconnected), false),
    ];
    for (how, answer, ended_it) in answers {
        for reading_out in [true, false] {
            let (answer_now, answering) = flume::unbounded();
            let Here { connection, hub, chat, conversation, ended, _say, .. } = here_where_ending_does(move || {
                answering.recv_timeout(waiting::LIMIT).unwrap();
                answer()
            });
            let mut conversation = if reading_out { conversation } else { Conversation::new(chat.id.clone()) };
            let ending = conversation.end(&hub);
            let later = connection.line_up(&chat.id);
            ended.recv_timeout(waiting::LIMIT).expect("the hub was never asked to end the mode");
            let (turned, turn) = flume::bounded(1);
            std::thread::spawn(move || {
                later.wait_turn();
                turned.send(()).unwrap();
            });
            waiting::thread::wait("the prompt to queue behind the end or go early", || {
                connection.line_waiters(&chat.id) == 1 || !turn.is_empty()
            });
            assert!(turn.is_empty(), "the hub {how}, reading out {reading_out}: the prompt went before the answer");

            answer_now.send(()).unwrap();

            let came = turn.recv_timeout(waiting::LIMIT);
            assert!(came.is_ok(), "the hub {how}, reading out {reading_out}: the prompt's turn never came");
            assert_eq!(ending.wait().is_ok(), ended_it, "the hub {how}, reading out {reading_out}");
        }
    }
}
