//! What a person can see and send again when delivery was never confirmed.

use protocol::capability::settings::Speed;
use protocol::event::EventBody;
use protocol::model::{ClientMessageId, Seq, SessionId};
use protocol::prompt::{ModelSelection, PromptFrom};
use protocol::worker::sessions::{Execution, Intent, PromptFailure};

use super::super::{Disposition, Ending, Submission, Timing, Unconfirmed};
use super::bench::{Bench, on, run, running, submission};
use super::reconciling::Back;
use super::worker_loss::never_told;
use crate::store::AddedBy;

pub(super) fn unconfirmed() -> PromptFailure {
    PromptFailure::Unconfirmed("the agent exited without saying whether it took the prompt".into())
}

#[tokio::test]
async fn unconfirmed_prompts_stay_in_log_order_even_when_the_last_one_was_queued_first() {
    let mut bench = Bench::running_a().await;
    bench.queue("a-later").await;
    bench.send_to_worker("z-first").await;
    bench.exits(true);
    bench.fails("z-first", unconfirmed());
    bench.runs(Execution::without_an_agent());
    bench.settled().await;

    bench.send("resume").await;
    let sent = bench.next_is("resume", Intent::Immediate).await;
    bench.takes(sent.opening.run.get(), &run().selection, "resume", "replacement").await;
    bench.next_is("a-later", Intent::SeparateTurn).await;
    bench.queue("review").await;
    bench.exits_on(sent.opening.run.get(), false);
    bench.fails("a-later", unconfirmed());
    bench.runs(Execution::without_an_agent());
    bench.next_is("review", Intent::SeparateTurn).await;
    assert_eq!(bench.disposition("a-later"), Disposition::Ended { how: Ending::Failed(unconfirmed()) });

    let order = ["z-first", "a-later"].map(|id| Unconfirmed { id: id.into(), withdrawn: false });
    let shown = bench.until("both unconfirmed prompts", |view| view.unconfirmed.len() == 2).await;
    assert_eq!(shown.unconfirmed, order);
    let bench = bench.restart_the_hub().await;
    assert_eq!(bench.view().unconfirmed, order);
}

#[tokio::test]
async fn the_person_can_send_an_unconfirmed_prompt_again_from_the_log_as_a_new_one_with_the_same_files() {
    let (session, shot) = (SessionId::from("s"), protocol::fixtures::image("shot"));
    for (lost, why, ended) in [
        (false, unconfirmed(), ["agent exited: Unexpected", "b unconfirmed"]),
        (true, never_told(), ["b unconfirmed", "agent exited: WorkerLost"]),
    ] {
        let mut bench = Bench::running_a().await;
        bench.store.add_attachment(&session, &shot, AddedBy::Client).unwrap();
        let selection = ModelSelection { speed: Speed::Fast, ..run().selection };
        bench.runs(on(1, &selection, running()));
        bench.settled().await;
        let mut with_file = submission("b", Timing::Now);
        with_file.prompt = with_file.prompt.with_selection(selection.clone());
        with_file.prompt.files = vec![shot.id.clone()];
        bench.chat.submit(with_file.clone()).await.unwrap();
        bench.prepared("b").await;
        let first = bench.delivery().await;
        assert_eq!(first.prompt.selection.as_deref(), Some(&selection));
        if lost {
            bench.disconnect().await;
            bench = bench.back(Back::RestartedToANewWorker).await;
            bench.caught_up().await;
        } else {
            bench.exits(true);
            bench.fails("b", unconfirmed());
            bench.runs(Execution::without_an_agent());
            bench.settled().await;
            bench = bench.restart_the_hub().await;
            bench.connect().await;
            bench.caught_up().await;
        }
        // A client retry has the old ID. Only an explicit resend makes a new prompt.
        bench.chat.submit(with_file).await.unwrap();
        bench.chat.send_now("b".into()).await.unwrap();
        assert!(bench.saved_queue().is_empty());
        assert!(!bench.store.let_go_of_attachment(&session, &shot.id).unwrap());

        let log = bench.store.read_events(&session, Seq::new(1), 100, u64::MAX, false).unwrap();
        let of_b = |body: &EventBody| matches!(body, EventBody::UserPrompt { client_msg_id: Some(id), .. } if id.as_str() == "b");
        let b = log.into_iter().map(|event| event.body).find(of_b);
        let Some(EventBody::UserPrompt { client_msg_id: Some(b), prompt, .. }) = b else { panic!("{b:?}") };
        assert_eq!(b.as_str(), "b");
        let files = prompt.files.iter().map(|file| file.id.clone()).collect();
        let prompt = prompt.with_files(files);
        let id = ClientMessageId::from("again");
        let (from, timing) = (PromptFrom::Person, Timing::Now);
        bench.chat.submit(Submission::new(id.clone(), prompt, from, timing)).await.unwrap();
        bench.prepared("again").await;

        let again = bench.delivery().await;
        assert_eq!((again.id, again.prompt), (id, first.prompt));
        bench.runs(on(again.opening.run.get(), &selection, running()));
        bench.accepts_on(again.opening.run.get(), "again");
        bench.settled().await;
        let failed = Disposition::Ended { how: Ending::Failed(why) };
        assert_eq!((bench.disposition("b"), bench.disposition("again")), (failed, Disposition::Delivered));
        assert_eq!(bench.view().unconfirmed, [Unconfirmed { id: "b".into(), withdrawn: false }]);
        assert_eq!(bench.log()[2..], ["b sent", ended[0], ended[1], "again sent", "again taken"]);
    }
}
