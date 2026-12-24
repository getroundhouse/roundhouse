use std::sync::Arc;

use protocol::capability::asking::QuestionAnswer;
use protocol::client::transcripts::{OutlineChange, OutlineCursor, OutlineOutcome, TranscriptsClient};
use protocol::event::{CompactedBy, CompactionOutcome, EventBody, SessionEvent, TurnOutcome};
use protocol::fixtures::events::{taken, text, user_prompt, within};
use protocol::fixtures::{question, turn_ended};
use protocol::model::{
    ChatQuestion, CompactionLine, PromptFrom, PromptLine, QuestionReply, Seq, SettledAt, Settlement,
};
use protocol::prompt::Prompt;
use rrpc::{Error, Update, Watch};
use tokio::time::timeout;

use super::{Pause, WAIT, application_session, revocable_service};
use crate::hub::tests::hub_in;
use crate::session::{LiveSession, Origin};

async fn record(session: &LiveSession, body: EventBody) -> SessionEvent {
    session.record(Origin::Hub, body, Some("raw".into())).await.unwrap().0
}

async fn changes(watch: &mut Watch<OutlineOutcome, Vec<OutlineChange>>, last: Seq) -> Vec<OutlineChange> {
    timeout(WAIT, async {
        let mut changes = Vec::new();
        while watch.through() < last.get() {
            let before = watch.through();
            match watch.next().await.unwrap() {
                Update::Value(value) => changes.extend(value),
                Update::Progress => {}
                Update::Replace(_) => panic!("the watch restarted"),
            }
            assert!(watch.through() > before);
        }
        assert_eq!(watch.through(), last.get());
        changes
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn the_watch_keeps_changes_during_delivery_and_between_pages_out_of_the_opening_list() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let long = user_prompt(&"📦".repeat(200));
    let initial = hub.store().seed_events(&"s".into(), &[(1, long.clone()), (2, long)]).unwrap();
    let chat = hub.live_session(&"s".into()).await.unwrap();
    let client = hub.updates.clients.connection();
    let (mut service, revoke) = revocable_service(hub, &client);
    service.limits.snapshot_bytes = 1024;
    service.limits.page_bytes = 32;
    let pause = Arc::new(Pause::default());
    let paused_session = application_session(service.clone(), Some(pause.clone()));
    let paused = TranscriptsClient::new(paused_session.client());
    let api_session = application_session(service, None);
    let api = TranscriptsClient::new(api_session.client());

    let opening = tokio::spawn(paused.outline(chat.id.clone(), None).watch());
    timeout(WAIT, pause.started.notified()).await.unwrap();
    let took = record(&chat, taken(initial[1].seq)).await;
    pause.resume.notify_one();
    let mut watch = opening.await.unwrap().unwrap();
    let OutlineOutcome::Found(first) = &watch.initial else { panic!() };
    assert_eq!(first.through, initial[1].seq);
    assert_eq!(watch.through(), first.through.get());
    assert_eq!(first.prompts, [PromptLine::of(&initial[0]).unwrap()]);
    let cursor = Some(OutlineCursor { from: first.next.unwrap(), through: first.through });

    let sent = record(&chat, user_prompt("Later")).await;
    let OutlineOutcome::Found(last) = api.outline(chat.id.clone(), cursor).snapshot().await.unwrap() else { panic!() };
    last.validate(&chat.id, cursor).unwrap();
    assert_eq!(last.next, None);
    assert_eq!(last.prompts, [PromptLine::of(&initial[1]).unwrap()]);
    assert_eq!(
        changes(&mut watch, sent.seq).await,
        [
            OutlineChange::Settled {
                prompt: initial[1].seq,
                at: SettledAt { seq: took.seq, place: took.place, how: Some(Settlement::Taken) }
            },
            OutlineChange::Prompt { line: PromptLine::of(&sent).unwrap(), client_msg_id: None },
        ]
    );

    revoke.send_replace(true);
    assert_eq!(timeout(WAIT, watch.next()).await.unwrap().err(), Some(Error::Unauthorized));
}

#[tokio::test]
async fn an_outline_confirms_sends_and_keeps_answer_and_compaction_lines_without_the_reply() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let api_session = application_session(service, None);
    let api = TranscriptsClient::new(api_session.client());
    let chat = hub.live_session(&"s".into()).await.unwrap();
    let mut watch = api.outline(chat.id.clone(), None).watch().await.unwrap();
    assert_eq!(watch.through(), 0);

    let questions = vec![ChatQuestion { question: question("Where?", &[], false), context: None }];
    let asked = EventBody::QuestionAsked { question_id: "q".into(), questions, reply: None, withdrawn: None };
    let question = record(&chat, asked).await;
    let child = record(&chat, within("child", text("m", "Child work"))).await;
    assert!(changes(&mut watch, child.seq).await.is_empty());
    let answers = vec![QuestionAnswer { picked: vec![], typed: Some("On main".into()) }];
    let from = PromptFrom::QuestionReply {
        question_id: "q".into(),
        asked: question.seq,
        asked_at: question.place,
        reply: Box::new(QuestionReply { by: None, answers }),
    };
    let prompt = Prompt::new("On\nmain");
    let sent = record(&chat, EventBody::UserPrompt { client_msg_id: Some("a".into()), prompt, from }).await;
    let dropped = record(&chat, EventBody::PromptDropped { prompt: sent.seq }).await;
    let ask = EventBody::CompactionAsked { client_msg_id: Some("c".into()), keeping: Some("Keep notes".into()) };
    let request = record(&chat, ask).await;
    let outcome = CompactionOutcome::Failed { error: Some("Busy".into()) };
    record(&chat, EventBody::AgentCompacted { asked: None, keeping: None, outcome }).await;
    let outcome = CompactionOutcome::Compacted {
        by: CompactedBy::Asked,
        before_tokens: Some(250),
        after_tokens: Some(42),
        took_ms: Some(20),
        summary: Some("Summary".into()),
    };
    let done = record(&chat, EventBody::AgentCompacted { asked: Some(request.seq), keeping: None, outcome }).await;
    record(&chat, text("m", "Reply")).await;
    let end = record(&chat, turn_ended(TurnOutcome::Cancelled)).await;

    let at = SettledAt { seq: dropped.seq, place: dropped.place, how: Some(Settlement::Dropped) };
    let line = PromptLine::of(&sent).unwrap();
    assert_eq!(line.text(), "On main");
    assert_eq!(
        changes(&mut watch, end.seq).await,
        [
            OutlineChange::Prompt { line, client_msg_id: Some("a".into()) },
            OutlineChange::Settled { prompt: sent.seq, at },
            OutlineChange::CompactionAsked { seq: request.seq, client_msg_id: "c".into() },
            OutlineChange::Compaction(CompactionLine::of(&done).unwrap()),
            OutlineChange::TurnEnded { seq: end.seq },
        ]
    );
}

#[tokio::test]
async fn a_change_too_large_for_one_frame_reopens_the_outline_at_a_fresh_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let chat = hub.live_session(&"s".into()).await.unwrap();
    let client = hub.updates.clients.connection();
    let (mut service, _revoke) = revocable_service(hub, &client);
    service.limits.frame_bytes = 256;
    service.limits.page_bytes = 32;
    let api_session = application_session(service, None);
    let api = TranscriptsClient::new(api_session.client());
    let mut watch = api.outline(chat.id.clone(), None).watch().await.unwrap();

    let large = record(&chat, user_prompt(&"📦".repeat(200))).await;
    let Update::Replace(OutlineOutcome::Found(fresh)) = timeout(WAIT, watch.next()).await.unwrap().unwrap() else {
        panic!("expected a fresh outline");
    };
    assert_eq!(fresh.through, large.seq);
    assert_eq!(fresh.prompts, [PromptLine::of(&large).unwrap()]);
    let next = record(&chat, user_prompt("Next")).await;
    assert_eq!(
        changes(&mut watch, next.seq).await,
        [OutlineChange::Prompt { line: PromptLine::of(&next).unwrap(), client_msg_id: None }]
    );
}
