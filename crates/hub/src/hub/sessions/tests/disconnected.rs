use protocol::event::EventBody;
use protocol::model::{Seq, SessionId};
use protocol::prompt::Prompt;

use crate::hub::Hub;
use crate::hub::carrying_on::Cause;
use crate::hub::stand_in_workers::{a_chat, hub_with_stand_in_workers};

fn log(hub: &Hub, chat: &SessionId) -> Vec<protocol::event::SessionEvent> {
    hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap()
}

#[tokio::test]
async fn a_prompt_sent_while_the_worker_is_disconnected_is_recorded_and_given_to_the_agent_once_it_is_back() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    hub.disconnected.mark(&workspace.id, &workspace.instance_id, Cause::ConnectionDropped, true, None);

    let (seq, _) = hub.session_prompt(chat.id.clone(), None, Prompt::new("while you were away"), None).await.unwrap();
    waiting::task::wait("delivery to wait for reconnect or launch early", || {
        hub.disconnected.waiters() == 1 || !asked.launches(&chat.id).is_empty()
    })
    .await;
    let waiting_events = log(&hub, &chat.id);
    let launched_while_away = asked.launches(&chat.id).len();
    hub.disconnected.clear(&workspace.id);
    waiting::task::wait("the prompt to be given", || asked.prompts_given(&chat.id).contains(&seq)).await;

    assert!(
        waiting_events.iter().any(|e| matches!(e.body, EventBody::UserPrompt { .. })),
        "the prompt is recorded as it's sent"
    );
    assert!(
        !waiting_events.iter().any(|e| matches!(e.body, EventBody::PromptDropped { .. })),
        "and not dropped: {waiting_events:#?}"
    );
    assert_eq!(launched_while_away, 0, "nothing was started on a worker that couldn't be reached");
}

#[tokio::test]
async fn a_chat_with_an_idle_agent_on_a_dropped_connection_records_its_loss_once() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    crate::hub::stand_in_workers::a_turn(&hub, &asked, &chat.id, Prompt::new("look into it"), None).await;
    let link = hub.workers.lock().get(&workspace.id).cloned().unwrap();
    hub.disconnected.mark(&workspace.id, &workspace.instance_id, Cause::ConnectionDropped, true, Some(link.id));
    let lost = |hub: &Hub| {
        log(hub, &chat.id)
            .iter()
            .filter(|e| {
                matches!(e.body, EventBody::AgentExited { reason: protocol::event::ExitReason::WorkerLost, .. })
            })
            .count()
    };

    let told = hub.tell_agents_lost(&workspace.id).await;
    let told_again = hub.tell_agents_lost(&workspace.id).await;

    assert_eq!((told.len(), told_again.len(), lost(&hub)), (1, 0, 1));
}

#[tokio::test]
async fn a_prompt_waiting_for_setup_holds_up_neither_the_next_prompt_nor_a_queued_one() {
    use crate::hub::setup::SetupGate;
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    waiting::task::wait("the first setup to finish", || hub.setup_gates.lock().is_empty()).await;
    hub.setup_gates.lock().insert(workspace.id.clone(), SetupGate::running());
    let sent = |text: &'static str| hub.session_prompt(chat.id.clone(), None, Prompt::new(text), None);

    let first = waiting::task::for_signal("the first prompt was answered", sent("first")).await;
    let second = waiting::task::for_signal("the second prompt was answered", sent("second")).await;
    let queued = waiting::task::for_signal(
        "a queued prompt was answered",
        hub.session_queue(chat.id.clone(), "q".into(), Prompt::new("later"), None),
    )
    .await;

    let (first, second) = (first.unwrap().0, second.unwrap().0);
    assert!(queued.is_ok(), "a queued prompt was answered");
    let recorded = log(&hub, &chat.id).iter().filter(|e| matches!(e.body, EventBody::UserPrompt { .. })).count();
    assert_eq!(recorded, 2);
    assert!(asked.prompts_given(&chat.id).is_empty(), "nothing is given while setup runs");
    hub.setup_gates.lock().remove(&workspace.id);
    waiting::task::wait("both prompts to be given", || asked.prompts_given(&chat.id).len() == 2).await;
    assert_eq!(asked.prompts_given(&chat.id), [first, second], "in the order they were sent");
}

#[tokio::test]
async fn prompts_sent_while_the_worker_is_disconnected_are_each_recorded_at_once_and_reach_the_agent_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    waiting::task::wait("the first setup to finish", || hub.setup_gates.lock().is_empty()).await;
    hub.disconnected.mark(&workspace.id, &workspace.instance_id, Cause::ConnectionDropped, true, None);
    let sent = |text: &'static str| hub.session_prompt(chat.id.clone(), None, Prompt::new(text), None);

    let first = waiting::task::for_signal("the first prompt was answered", sent("first")).await;
    let second = waiting::task::for_signal("the second prompt was answered", sent("second")).await;

    let (first, second) = (first.unwrap().0, second.unwrap().0);
    assert!(asked.prompts_given(&chat.id).is_empty());
    hub.disconnected.clear(&workspace.id);
    waiting::task::wait("both prompts to be given", || asked.prompts_given(&chat.id).len() == 2).await;
    assert_eq!(asked.prompts_given(&chat.id), [first, second]);
}
