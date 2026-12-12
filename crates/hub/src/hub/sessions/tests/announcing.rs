//! What the feed tells of a chat, which is what a sidebar shows of it.

use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::client::HubNotice;
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::fixtures::events::text;
use protocol::fixtures::turn_ended;
use protocol::model::{AgentKind, Session, SessionId, SessionStatus, SetupStatus};
use protocol::prompt::Prompt;

use crate::hub::Notices;
use crate::hub::stand_in_workers::{TIMEOUT, a_chat, a_turn, hub_with_stand_in_workers, the_agent_says, titling};

/// What the feed has told so far.
fn told(feed: &mut Notices) -> Vec<HubNotice> {
    std::iter::from_fn(|| feed.try_recv().ok().map(Arc::unwrap_or_clone)).collect()
}

/// What the feed tells, until what it has told is `done`.
async fn told_until(feed: &mut Notices, what: &str, done: impl Fn(&[HubNotice]) -> bool) -> Vec<HubNotice> {
    let mut told = Vec::new();
    while !done(&told) {
        match tokio::time::timeout(TIMEOUT, feed.recv()).await {
            Ok(Ok(notice)) => told.push(Arc::unwrap_or_clone(notice)),
            _ => panic!("timed out waiting for {what}, with {told:?} told"),
        }
    }
    told
}

fn of_chat<'a>(told: &'a [HubNotice], chat: &SessionId) -> Vec<&'a Session> {
    let of_it = |notice: &'a HubNotice| {
        let HubNotice::Session(session) = notice else { return None };
        (session.id == *chat).then_some(session)
    };
    told.iter().filter_map(of_it).collect()
}

/// Making a chat is doing something in its workspace, which moves the workspace up the sidebar.
#[tokio::test]
async fn a_new_chat_is_announced_and_its_workspace_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let mut feed = hub.subscribe_feed();
    let workspace = hub.workspace_create("r".into(), None, None, None).await.unwrap();
    let set_up = |notice: &HubNotice| {
        let HubNotice::Workspace(made) = notice else { return false };
        made.id == workspace.id && made.setup == SetupStatus::Succeeded
    };
    told_until(&mut feed, "the workspace's setup", |told| told.iter().any(set_up)).await;

    let chat = hub.session_create(workspace.id.clone(), AgentKind::Claude, Settings::default(), None).await.unwrap();

    let of_these = |notice: &&HubNotice| {
        matches!(notice, HubNotice::Session(session) if session.id == chat.id)
            || matches!(notice, HubNotice::Workspace(it) if it.id == workspace.id)
    };
    let its_workspace = |notice: &HubNotice| matches!(notice, HubNotice::Workspace(it) if it.id == workspace.id);
    let told = told_until(&mut feed, "its workspace", |told| told.iter().any(its_workspace)).await;
    let [HubNotice::Session(made), HubNotice::Workspace(moved)] = &told.iter().filter(of_these).collect::<Vec<_>>()[..]
    else {
        panic!("the chat, then its workspace: {told:?}")
    };
    assert_eq!(made, &chat);
    assert_eq!(moved.user_active_at_ms, Some(chat.created_at_ms), "moved up as the chat was made");
}

/// Most of what an agent says changes nothing a sidebar shows of its chat, and is told only to those following it. The
/// second turn is the one counted, since the first titles the chat in its own time.
#[tokio::test]
async fn a_chat_is_announced_for_each_change_to_it_and_not_for_each_event() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    titling(&hub, &workspace.id, &asked, |_| Ok("Say hello".to_string()));
    let mut feed = hub.subscribe_feed();
    a_turn(&hub, &asked, &chat.id, Prompt::new("hello"), None).await;
    let generated = |notice: &HubNotice| {
        of_chat(std::slice::from_ref(notice), &chat.id).iter().any(|it| it.title.as_deref() == Some("Say hello"))
    };
    told_until(&mut feed, "the first turn's generated title", |told| told.iter().any(generated)).await;
    // What else the first turn told isn't counted.
    told(&mut feed);

    let (seq, _) = hub.session_prompt(chat.id.clone(), None, Prompt::new("and again"), None).await.unwrap();
    let sent = told(&mut feed);
    waiting::task::until(TIMEOUT, "the prompt to be given", || asked.prompts_given(&chat.id).contains(&seq)).await;
    the_agent_says(&hub, &asked, &chat.id, [EventBody::PromptTaken { prompt: seq }]).await;
    // The prompt being taken is a change, to what the agent has yet to take.
    told(&mut feed);
    let said = (0..5).map(|n| text(&format!("msg-{n}"), "Hello"));
    the_agent_says(&hub, &asked, &chat.id, said).await;
    let while_it_spoke = told(&mut feed);
    let ending = [turn_ended(TurnOutcome::Success), EventBody::AgentState { state: AgentRunState::Idle }];
    the_agent_says(&hub, &asked, &chat.id, ending).await;
    let ended = told(&mut feed);

    let [running] = of_chat(&sent, &chat.id)[..] else { panic!("the chat once as the prompt is sent: {sent:?}") };
    assert_eq!(running.status, SessionStatus::Running);
    let moved = |notice: &HubNotice| {
        let HubNotice::Workspace(it) = notice else { return false };
        it.id == workspace.id && it.user_active_at_ms == running.user_active_at_ms
    };
    assert!(sent.iter().any(moved), "its workspace moved up as the prompt was sent: {sent:?}");
    assert_eq!(of_chat(&while_it_spoke, &chat.id), Vec::<&Session>::new(), "none for what the agent said");
    let shown: Vec<_> = of_chat(&ended, &chat.id).iter().map(|it| (it.status, it.title.as_deref())).collect();
    assert_eq!(shown, [(SessionStatus::Idle, Some("Say hello"))], "one for the turn's end");
}
