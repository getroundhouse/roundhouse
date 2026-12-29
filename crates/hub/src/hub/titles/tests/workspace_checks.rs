use protocol::client::HubNotice;
use protocol::client::switches::Switch;
use protocol::event::EventBody;
use protocol::event::titles::{Outcome, Reason, WorkspaceTitleCheck};
use protocol::model::{Seq, SessionId, TitleSource};
use protocol::prompt::Prompt;
use protocol::worker::one_off::{CheckTitle, TitleReply};
use test_worker::WorkerAnswer;

use super::titling::Named;
use crate::hub::stand_in_workers::{TIMEOUT, first_prompt, first_reply, sends, the_agent_says};

#[tokio::test]
async fn one_workspace_check_lands_in_the_chat_that_started_the_batch() {
    batch(r#"{"workspace":"Import and export CSV"}"#, Outcome::Changed, None).await;
}

#[tokio::test]
async fn a_null_workspace_title_keeps_the_title() {
    batch(r#"{"workspace":null}"#, Outcome::Kept, None).await;
}

#[tokio::test]
async fn the_string_null_is_an_invalid_workspace_title() {
    batch(r#"{"workspace":"null"}"#, Outcome::Failed, Some(Reason::InvalidReply)).await;
}

async fn batch(reply: &'static str, outcome: Outcome, reason: Option<Reason>) {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    answer_titles(&named, reply);
    // Advancing the clock during either delivery can time out the command and disconnect the worker.
    let start = async |chat: &SessionId, text: &str| {
        let prompt = sends(&named.hub, chat, Prompt::new(text)).await;
        the_agent_says(&named.hub, &named.asked, chat, [EventBody::PromptTaken { prompt }]).await;
    };
    start(&named.chat.id, "Export CSV").await;
    named.generated(&named.chat.id).await;
    let second = named.another_chat().await;
    let mut feed = named.hub.subscribe_feed();
    start(&second.id, "Import CSV").await;
    // The database can already show the title while the hub is still scheduling its timer.
    let mut announced = async |id: &SessionId| {
        waiting::task::for_signal("the hub to announce a title", async {
            loop {
                if let HubNotice::Session(chat) = feed.recv().await.unwrap().as_ref()
                    && chat.id == *id
                    && chat.title_source == TitleSource::Generated
                {
                    break;
                }
            }
        })
        .await;
    };
    announced(&second.id).await;
    let third = named.another_chat().await;
    start(&third.id, "Private CSV test").await;
    announced(&third.id).await;
    assert!(named.later_calls().is_empty());
    tokio::time::pause();
    tokio::time::advance(std::time::Duration::from_secs(16)).await;
    tokio::time::resume();
    waiting::task::until(TIMEOUT, "a single workspace check", || !checks(&named, &second.id).is_empty()).await;
    let expected = if outcome == Outcome::Changed { "Import and export CSV" } else { "Export CSV" };
    assert_eq!(named.workspace().title.as_deref(), Some(expected));
    let calls = named.later_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].instructions, super::super::answers::WORKSPACE.trim());
    let data: serde_json::Value = serde_json::from_str(&calls[0].context).unwrap();
    assert_eq!(data["current"], "Export CSV");
    assert_eq!(data["chats"][0]["title"], "Export CSV");
    assert_eq!(data["chats"].as_array().unwrap().len(), 3);
    assert!(checks(&named, &named.chat.id).is_empty());
    assert!(checks(&named, &third.id).is_empty());
    let batch = checks(&named, &second.id);
    assert_eq!(batch.len(), 1);
    assert_eq!((batch[0].check.outcome, batch[0].check.reason), (outcome, reason));
    assert_eq!(batch[0].changed_titles, 2);
    assert_eq!(batch[0].chats, Some(3));
    assert_eq!(batch[0].summaries, Some(3));
    assert!(!serde_json::to_string(&batch[0]).unwrap().contains("CSV"));
}

fn checks(named: &Named, id: &SessionId) -> Vec<WorkspaceTitleCheck> {
    named
        .hub
        .store
        .read_events(id, Seq::FIRST, u32::MAX, u64::MAX, false)
        .unwrap()
        .into_iter()
        .filter_map(|event| {
            let EventBody::WorkspaceTitleChecked(result) = event.body else { return None };
            Some(*result)
        })
        .collect()
}

fn answer_titles(named: &Named, reply: &'static str) {
    named.asked.worker(&named.made.id).on(move |call: &CheckTitle| {
        let answer =
            first_prompt(call).map_or_else(|| TitleReply { title: reply.to_owned() }, |name| first_reply(&name));
        Some(WorkerAnswer::Now(Ok(answer)))
    });
}
