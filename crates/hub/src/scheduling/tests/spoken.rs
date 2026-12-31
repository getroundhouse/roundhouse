//! Conversation mode: who can say a prompt out loud, and how each reply ended for the person.

use protocol::capability::{Claimed, Control};
use protocol::event::{ChatEvent, ContentBlock, EventBody, TurnOutcome};
use protocol::model::{
    ClientDevice, Ending, InteractionMode, MessageId, ReplyPlace, RunId, Seq, SettledBy, SpokenThrough,
};
use protocol::prompt::Prompt;
use protocol::worker::executions::{AgentRun, ControlOutcome, Execution, Foreground, Intent, Said, WorkerEvent};
use test_worker::ExecutionCommand;
use tokio::sync::watch;
use waiting::task::for_signal;

use super::super::{Refusal, Submission, SubmitError, Timing};
use super::bench::{Bench, run, running, submission};
use crate::store::{Store, StoreError};

fn studio() -> ClientDevice {
    ClientDevice { id: "d1".into(), name: "Mac Studio".into() }
}

fn air() -> ClientDevice {
    ClientDevice { id: "d2".into(), name: "MacBook Air".into() }
}

fn spoken(id: &str, timing: Timing, device: Option<ClientDevice>) -> Submission {
    let typed = submission(id, timing);
    Submission { prompt: Prompt { spoken: true, ..typed.prompt.clone() }, device: device.map(|d| d.id), ..typed }
}

fn at(message: &str, through: u32) -> SpokenThrough {
    SpokenThrough { message: message.into(), through: ReplyPlace { block: 0, through } }
}

fn stopped(through: u32) -> Ending {
    Ending::Stopped { through: ReplyPlace { block: 0, through } }
}

fn refusal<T>(result: Result<T, SubmitError>) -> Option<Refusal> {
    let refused = result.err()?;
    let (SubmitError::Refused(refusal) | SubmitError::Store(StoreError::Refused(refusal))) = refused else {
        return None;
    };
    Some(refusal)
}

impl Bench {
    async fn converses_on(&self, device: ClientDevice) -> Result<(), SubmitError> {
        self.chat.change(move |store, chat| store.start_conversation(chat, &device)).await
    }

    async fn stops_conversing(&self) {
        self.chat.change(Store::end_conversation).await.unwrap();
    }

    async fn reads_out(
        &self,
        device: ClientDevice,
        through: SpokenThrough,
        connection: &watch::Sender<bool>,
    ) -> Result<(), SubmitError> {
        let closed = connection.subscribe();
        self.chat.change(move |store, chat| store.read_out(chat, Some(&device), through, closed)).await
    }

    async fn heard(&self, device: Option<ClientDevice>, message: &str, ending: Ending) -> Result<(), SubmitError> {
        let message = MessageId::from(message);
        self.chat.change(move |store, chat| store.reply_ended(chat, device.as_ref(), &message, ending)).await
    }

    fn ending(&self, message: &str) -> Option<(Ending, SettledBy)> {
        self.store.reply_heard(&"s".into(), &message.into()).unwrap().map(|heard| (heard.ending, heard.settled_by))
    }

    async fn being_read(&self) -> Option<SpokenThrough> {
        self.owners.transcript(&self.store, &"s".into()).await.unwrap().writing(None, false).1.speaking
    }

    /// Each prompt in the log, with whether it was said out loud and the mode it was recorded under.
    fn prompts(&self) -> Vec<(String, bool, InteractionMode)> {
        let events = self.store.read_events(&"s".into(), Seq::FIRST, 100, u64::MAX, false).unwrap();
        let prompt = |event: ChatEvent| {
            let EventBody::UserPrompt { client_msg_id: Some(id), prompt, .. } = event.body else { return None };
            Some((id.to_string(), prompt.spoken, event.interaction))
        };
        events.into_iter().filter_map(prompt).collect()
    }

    /// The device of each rule in the log that says the mode came on.
    fn rules(&self) -> Vec<ClientDevice> {
        let events = self.store.read_events(&"s".into(), Seq::FIRST, 100, u64::MAX, false).unwrap();
        let rule = |event: ChatEvent| {
            let EventBody::ConversationStarted { device } = event.body else { return None };
            assert_eq!(event.interaction, InteractionMode::Conversation, "the rule is the mode's first event");
            Some(device)
        };
        events.into_iter().filter_map(rule).collect()
    }

    fn replies(&self, message: &str, block: ContentBlock) {
        let body = EventBody::Assistant {
            message_id: Some(message.into()),
            subagent: None,
            model: None,
            blocks: vec![block],
            first_index: None,
        };
        let said = Box::new(Said { body, timing: None, raw: None, files: Vec::new() });
        self.report(WorkerEvent::Said { run: RunId::new(1), said });
    }
}

/// In a turn, last told of this mode. `hears` says whether it takes being told of another.
fn told(interaction: InteractionMode, hears: bool) -> Execution {
    let mut run = AgentRun { interaction, ..run() };
    if let Some(claims) = &mut run.capabilities {
        claims.output.cover_lines = hears.then_some(Claimed {});
    }
    Execution { run: Some(run), ..running() }
}

#[tokio::test]
async fn the_log_has_a_rule_each_time_the_mode_comes_on_and_none_as_it_moves() {
    let bench = Bench::new().await;
    bench.converses_on(studio()).await.unwrap();
    bench.converses_on(ClientDevice { name: "Studio".into(), ..studio() }).await.unwrap();
    assert_eq!(bench.saved().interaction.device(), Some(&studio()), "the same device, renamed");
    bench.converses_on(air()).await.unwrap();
    assert_eq!(bench.saved().interaction.device(), Some(&air()));
    assert_eq!(bench.rules(), [studio()]);

    bench.stops_conversing().await;
    bench.stops_conversing().await;
    assert!(bench.saved().interaction.is_typing());
    bench.converses_on(air()).await.unwrap();
    assert_eq!(bench.rules(), [studio(), air()]);

    bench.stops_conversing().await;
    bench.chat.close_anyway().await.unwrap();
    assert_eq!(refusal(bench.converses_on(studio()).await), Some(Refusal::ChatClosed));
}

#[tokio::test]
async fn only_the_device_with_the_conversation_can_say_a_prompt_or_how_a_reply_went() {
    let bench = Bench::new().await;
    let elsewhere = Some(Refusal::ConversationElsewhere);
    let off = Some(Refusal::ConversationOff);
    assert_eq!(refusal(bench.chat.submit(spoken("a", Timing::Now, Some(studio()))).await), off);
    assert_eq!(refusal(bench.heard(Some(studio()), "m", Ending::ToTheEnd).await), off);

    bench.converses_on(studio()).await.unwrap();
    let (reading, _) = watch::channel(false);
    for device in [Some(air()), None] {
        assert_eq!(refusal(bench.chat.submit(spoken("a", Timing::Now, device.clone())).await), elsewhere);
        assert_eq!(refusal(bench.chat.submit(spoken("a", Timing::Later, device.clone())).await), elsewhere);
        assert_eq!(refusal(bench.heard(device, "m", Ending::ToTheEnd).await), elsewhere);
    }
    assert_eq!(refusal(bench.reads_out(air(), at("m", 1), &reading).await), elsewhere);

    assert_eq!((bench.prompts(), bench.saved().queue), (Vec::new(), Vec::new()));
    assert_eq!((bench.ending("m"), bench.being_read().await), (None, None));
    assert_eq!(bench.saved().interaction.device(), Some(&studio()), "a refusal leaves the mode on");
}

#[tokio::test]
async fn a_prompt_said_out_loud_stays_so_unless_it_leaves_the_queue_once_the_mode_is_off() {
    let mut bench = Bench::new().await;
    bench.converses_on(studio()).await.unwrap();
    bench.chat.submit(spoken("said", Timing::Now, Some(studio()))).await.unwrap();
    let delivery = bench.next_is("said", Intent::Immediate).await;
    assert!(delivery.prompt.spoken);
    assert_eq!(delivery.opening.interaction, InteractionMode::Conversation);
    let converses = told(InteractionMode::Conversation, false);
    bench.runs(converses.clone());
    bench.accepts("said");

    for waiting in ["in the mode", "after it"] {
        bench.chat.submit(spoken(waiting, Timing::Later, Some(studio()))).await.unwrap();
    }
    bench.queue("typed for later").await;
    assert!(!bench.saved().interaction.is_typing(), "only what's typed to go now ends it");
    bench.turn_ends(TurnOutcome::Success);
    bench.runs(Execution { foreground: Foreground::Idle, ..converses.clone() });
    assert!(bench.next_is("in the mode", Intent::SeparateTurn).await.prompt.spoken);
    bench.runs(Execution { foreground: Foreground::Running { turn: 2 }, ..converses });
    bench.accepts("in the mode");
    bench.settled().await;

    bench.send("typed").await;
    assert!(bench.saved().interaction.is_typing());
    let again = bench.chat.submit(spoken("said", Timing::Now, Some(studio()))).await.unwrap();
    assert!(again.again, "a retry gets the answer it had, though nothing more can be said");
    let late = bench.chat.submit(spoken("late", Timing::Now, Some(studio()))).await;
    assert_eq!(refusal(late), Some(Refusal::ConversationOff));

    let typed = bench.next_is("typed", Intent::Immediate).await;
    assert_eq!((typed.prompt.spoken, typed.opening.interaction), (false, InteractionMode::Typing));
    bench.accepts("typed");
    bench.ends_its_turn(2);
    assert!(!bench.next_is("after it", Intent::SeparateTurn).await.prompt.spoken, "nobody listens for a reply");
    let (on, off) = (InteractionMode::Conversation, InteractionMode::Typing);
    let logged = [("said", true, on), ("in the mode", true, on), ("typed", false, off), ("after it", false, off)];
    assert_eq!(bench.prompts(), logged.map(|(id, spoken, mode)| (id.to_owned(), spoken, mode)));
}

#[tokio::test]
async fn a_run_that_hears_of_the_mode_is_told_once_each_time_it_changes() {
    let (on, off) = (InteractionMode::Conversation, InteractionMode::Typing);
    for hears in [true, false] {
        let mut bench = Bench::running_a().await;
        bench.runs(told(off, hears));
        bench.settled().await;
        bench.converses_on(studio()).await.unwrap();
        if hears {
            bench.is_told(on).await;
        }
        bench.converses_on(air()).await.unwrap();
        bench.stops_conversing().await;
        if hears {
            bench.is_told(off).await;
        }
        // Stop is the next it hears, so moving the conversation said nothing.
        bench.request_stop().await;
    }
}

#[tokio::test]
async fn the_place_being_read_moves_only_forward_until_the_device_says_how_the_reply_ended() {
    let bench = Bench::new().await;
    bench.converses_on(studio()).await.unwrap();
    let (connection, _) = watch::channel(false);
    bench.reads_out(studio(), at("m", 10), &connection).await.unwrap();
    bench.reads_out(studio(), at("m", 4), &connection).await.unwrap();
    bench.settled().await;
    assert_eq!(bench.being_read().await, Some(at("m", 10)));

    let cut = Ending::TalkedOver { through: ReplyPlace { block: 0, through: 12 } };
    bench.heard(Some(studio()), "m", cut).await.unwrap();
    bench.heard(Some(studio()), "m", Ending::ToTheEnd).await.unwrap();
    bench.reads_out(studio(), at("m", 20), &connection).await.unwrap();
    bench.settled().await;
    assert_eq!((bench.ending("m"), bench.being_read().await), (Some((cut, SettledBy::Device)), None));
}

#[tokio::test]
async fn a_closed_connection_settles_its_reply_and_the_device_can_put_that_right() {
    let bench = Bench::new().await;
    bench.converses_on(studio()).await.unwrap();
    let [first, second, third] = [(); 3].map(|()| watch::Sender::new(false));
    bench.reads_out(studio(), at("m1", 12), &first).await.unwrap();
    first.send_replace(true);
    bench.settles("m1").await;
    assert_eq!(bench.ending("m1"), Some((stopped(12), SettledBy::Hub)));
    assert_eq!(bench.being_read().await, None);

    bench.reads_out(studio(), at("m1", 15), &second).await.unwrap();
    bench.heard(Some(studio()), "m1", Ending::ToTheEnd).await.unwrap();
    assert_eq!(bench.ending("m1"), Some((Ending::ToTheEnd, SettledBy::Device)));

    bench.reads_out(studio(), at("m2", 5), &second).await.unwrap();
    bench.reads_out(studio(), at("m2", 9), &third).await.unwrap();
    second.send_replace(true);
    bench.settled().await;
    assert_eq!(bench.being_read().await, Some(at("m2", 9)), "it went on elsewhere");
    // A connection that goes without a word has closed too.
    drop(third);
    bench.settles("m2").await;
    assert_eq!(bench.ending("m2"), Some((stopped(9), SettledBy::Hub)));
}

impl Bench {
    /// The next command says so, and the run takes it.
    async fn is_told(&mut self, interaction: InteractionMode) {
        let command = self.commanded().await.command;
        let ExecutionCommand::Control(asked) = command else { panic!("{command:?}") };
        assert_eq!(asked.control.as_deref(), Some(&Control::Interaction { mode: interaction }));
        self.runs(told(interaction, true));
        let (id, run) = (asked.id, asked.run);
        self.report(WorkerEvent::ControlCompleted { id, run, control: asked.control, outcome: ControlOutcome::Done });
        self.settled().await;
    }

    async fn settles(&self, message: &str) {
        for_signal("the reply to be settled", async {
            while self.ending(message).is_none() {
                tokio::task::yield_now().await;
            }
        })
        .await;
        self.settled().await;
    }
}

#[derive(Clone, Copy, Debug)]
enum Leaving {
    TurnedOff,
    Typed,
    TakenOver,
}

#[tokio::test]
async fn leaving_the_conversation_settles_what_its_device_had_yet_to_read_out() {
    for leaving in [Leaving::TurnedOff, Leaving::Typed, Leaving::TakenOver] {
        let bench = Bench::running_a().await;
        bench.replies("before", ContentBlock::text("Hello"));
        bench.settled().await;
        bench.converses_on(studio()).await.unwrap();
        bench.replies("reading", ContentBlock::text("One"));
        bench.replies("unread", ContentBlock::text("Two"));
        bench.replies("silent", ContentBlock::Thinking { form: None, text: "Hm".into() });
        bench.settled().await;
        let (connection, _) = watch::channel(false);
        bench.reads_out(studio(), at("reading", 3), &connection).await.unwrap();

        match leaving {
            Leaving::TurnedOff => bench.stops_conversing().await,
            Leaving::Typed => bench.send("b").await,
            Leaving::TakenOver => bench.converses_on(air()).await.unwrap(),
        }
        bench.settled().await;

        assert_eq!(bench.ending("reading"), Some((stopped(3), SettledBy::Hub)), "{leaving:?}");
        assert_eq!(bench.ending("unread"), Some((Ending::NotReadOut, SettledBy::Hub)), "{leaving:?}");
        assert_eq!((bench.ending("before"), bench.ending("silent")), (None, None), "{leaving:?}");
        assert_eq!(bench.being_read().await, None, "{leaving:?}");
    }
}

#[tokio::test]
async fn playback_keeps_an_open_chat_until_the_connection_ends() {
    let bench = Bench::offline().await;
    let id = "s".into();
    let mut work = bench.owners.observe_work(&id).unwrap();
    let (connection, _) = watch::channel(false);
    bench.converses_on(studio()).await.unwrap();
    bench.reads_out(studio(), at("m", 8), &connection).await.unwrap();
    bench.settled_offline().await;
    drop(bench.chat);

    drop(connection);
    for_signal("the scheduler to leave memory", async { while work.changed().await.is_ok() {} }).await;
    let heard = bench.store.reply_heard(&id, &"m".into()).unwrap().unwrap();
    assert_eq!((heard.ending, heard.settled_by), (stopped(8), SettledBy::Hub));
}
