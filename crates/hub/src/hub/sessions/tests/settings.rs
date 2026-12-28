use protocol::capability::Control;
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::{Effort, Effort as Level, Settings};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::event::{EventBody, ExitReason};
use protocol::model::{AgentKind, CacheRequest, CacheTtl, ModelName, Seq, Session, SessionId, SetupStatus};
use protocol::prompt::Prompt;
use protocol::worker::{SetupDone, WorkerRequest, WorkerResponse};

use crate::hub::Hub;
use crate::hub::stand_in_workers::{
    Asked, TIMEOUT, a_chat, a_turn, answering_first, cache_held, hub_with_stand_in_workers, the_agent_says,
};
use crate::hub::tests::claimed;
use crate::session::ChatSettings;

fn in_mode(mode: ApprovalMode) -> Settings {
    Settings { mode: Some(mode), ..Settings::default() }
}

fn on_model(model: &'static str) -> Settings {
    Settings { model: Some(ModelName::named(model)), ..Settings::default() }
}

fn at(effort: Effort) -> Settings {
    Settings { effort: Some(effort), ..Settings::default() }
}

fn named(model: &'static str, plan: bool, effort: Level) -> Settings {
    let claims = claimed().approvals.modes.unwrap();
    let mode = if plan { claims.others[0] } else { claims.default };
    Settings { model: Some(ModelName::named(model)), mode: Some(mode), effort: Some(effort), ..Settings::default() }
}

fn modes_logged(hub: &Hub, chat: &SessionId) -> Vec<ApprovalMode> {
    mode_events(hub, chat).into_iter().map(|(mode, _)| mode).collect()
}

fn mode_events(hub: &Hub, chat: &SessionId) -> Vec<(ApprovalMode, i64)> {
    let log = hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap();
    let mode = |event: protocol::event::SessionEvent| {
        let EventBody::AgentMode { mode, .. } = event.body else { return None };
        Some((mode, event.seq.get().cast_signed()))
    };
    log.into_iter().filter_map(mode).collect()
}

fn settings_written(hub: &Hub) -> Vec<Option<i64>> {
    let writes = hub.store.holding_writes();
    let mut statement = writes.prepare("SELECT seq FROM settings_writes ORDER BY rowid").unwrap();
    statement.query_map([], crate::store::columns::OneValue::read).unwrap().collect::<Result<_, _>>().unwrap()
}

fn changes_asked(asked: &Asked, chat: &SessionId) -> Vec<Settings> {
    asked.requests(|request| {
        let WorkerRequest::AgentControl(asked) = request else { return None };
        let Control::Change(settings) = &asked.control else { return None };
        (asked.session_id == *chat).then(|| settings.clone())
    })
}

fn last_told(feed: &mut crate::hub::Notices, chat: &SessionId) -> Option<Session> {
    std::iter::from_fn(|| feed.try_recv().ok().map(std::sync::Arc::unwrap_or_clone))
        .filter_map(|notice| {
            let HubNotice::Session(told) = notice else { return None };
            (told.id == *chat).then_some(told)
        })
        .last()
}

fn record(hub: &Hub, chat: &SessionId) -> ChatSettings {
    ChatSettings::of(&hub.store.get_session(chat).unwrap().session)
}

async fn crash(hub: &std::sync::Arc<Hub>, asked: &Asked, chat: &SessionId) {
    let exited =
        EventBody::AgentExited { reason: ExitReason::Unexpected, code: Some(3), signal: None, stderr_tail: vec![] };
    the_agent_says(hub, asked, chat, [exited]).await;
}

/// The hub logs each change of mode itself, in the transaction that saves the settings, so no hub that stops between
/// two writes can leave the record in a mode the log never says it changed to.
#[tokio::test]
async fn a_change_with_no_agent_running_is_saved_leaving_the_rest_and_the_first_launch_is_given_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let mut feed = hub.subscribe_feed();
    // How far the log had got at each write of the chat's settings, which only recording an event moves.
    let watch = "CREATE TEMP TABLE settings_writes (seq INTEGER);
        CREATE TEMP TRIGGER settings_written AFTER UPDATE OF model, mode, effort ON chat_execution BEGIN
            INSERT INTO settings_writes SELECT last_seq FROM chats WHERE id = NEW.chat_id;
        END";
    hub.store.holding_writes().execute_batch(watch).unwrap();

    let planning = hub.session_configure(chat.id.clone(), in_mode(protocol::fixtures::plan_mode())).await.unwrap();
    let told = last_told(&mut feed, &chat.id);
    let on_haiku = hub.session_configure(chat.id.clone(), on_model("haiku")).await.unwrap();
    hub.session_configure(chat.id.clone(), in_mode(protocol::fixtures::plan_mode())).await.unwrap();
    let low = hub.session_configure(chat.id.clone(), at(Effort::Low)).await.unwrap();
    let logged = modes_logged(&hub, &chat.id);
    let written = settings_written(&hub);
    let launch = a_turn(&hub, &asked, &chat.id, Prompt::new("go"), None).await;

    let described = ChatSettings::of(&chat);
    let plan = ChatSettings { mode: protocol::fixtures::plan_mode(), ..described.clone() };
    assert_eq!(ChatSettings::of(&planning), plan, "the model and the effort as they were");
    assert_eq!(told.as_ref(), Some(&planning), "every client heard of it");
    let haiku = ChatSettings { model: ModelName::named("haiku"), ..plan };
    assert_eq!(ChatSettings::of(&on_haiku), haiku, "the mode as it was");
    let expected = ChatSettings { effort: Effort::Low, ..haiku };
    assert_eq!(ChatSettings::of(&low), expected, "the model and the mode as they were");
    assert_eq!(record(&hub, &chat.id), expected, "as the record says");
    assert_eq!(logged, [protocol::fixtures::plan_mode()], "once, since the others changed no mode");
    let [(_, mode_changed)] = mode_events(&hub, &chat.id)[..] else { panic!("one change of mode was logged") };
    assert_eq!(written[0], Some(mode_changed), "the change of mode, in the transaction that logged it");
    assert_eq!(written, [Some(mode_changed); 4], "once for each change, the others with nothing logged");
    assert_eq!(changes_asked(&asked, &chat.id), [], "no agent was running to ask");
    assert_eq!(launch.settings, named("haiku", true, Level::Low));
    assert_eq!(
        modes_logged(&hub, &chat.id),
        [protocol::fixtures::plan_mode()],
        "starting in plan mode isn't a change of mode"
    );
}

/// Another model's cache doesn't hold the conversation, so the next request finds nothing cached.
#[tokio::test]
async fn choosing_another_model_leaves_nothing_cached_and_choosing_the_same_leaves_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let request = CacheRequest {
        sent_ms_ago: 0,
        ttl: Some(CacheTtl::OneHour),
        read_tokens: 0,
        written_tokens: 80_000,
        model: None,
        first_for_prompt: true,
    };
    a_turn(&hub, &asked, &chat.id, Prompt::new("go"), Some(request)).await;
    let cached = cache_held(&hub, &chat);

    hub.session_configure(chat.id.clone(), Settings { model: Some(chat.model.clone()), ..Settings::default() })
        .await
        .unwrap();
    let on_the_same = cache_held(&hub, &chat);
    hub.session_configure(chat.id.clone(), on_model("haiku")).await.unwrap();

    assert_eq!(cached.as_ref().map(|held| held.tokens), Some(80_000));
    assert_eq!(on_the_same, cached, "the same model's cache still holds the conversation");
    assert_eq!(cache_held(&hub, &chat), None, "another model's holds none of it");
}

/// The agent says itself that it has changed mode, so the hub leaves that out of the log.
#[tokio::test]
async fn a_change_while_the_agent_runs_is_handed_to_it_and_saved_and_the_next_launch_is_given_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    a_turn(&hub, &asked, &chat.id, Prompt::new("go"), None).await;
    let everything = Settings { model: Some(ModelName::named("haiku")), ..in_mode(protocol::fixtures::plan_mode()) };
    let everything = Settings { effort: Some(Effort::Low), ..everything };

    let changed = hub.session_configure(chat.id.clone(), everything).await.unwrap();
    let launched_by_then = asked.launches(&chat.id).len();
    crash(&hub, &asked, &chat.id).await;
    let next = a_turn(&hub, &asked, &chat.id, Prompt::new("go on"), None).await;

    let expected = ChatSettings {
        speed: protocol::capability::settings::Speed::Standard,
        model: ModelName::named("haiku"),
        mode: protocol::fixtures::plan_mode(),
        effort: Effort::Low,
    };
    assert_eq!(changes_asked(&asked, &chat.id), [named("haiku", true, Level::Low)]);
    assert_eq!((ChatSettings::of(&changed), record(&hub, &chat.id)), (expected.clone(), expected));
    assert_eq!(launched_by_then, 1, "the agent took it as it ran");
    assert_eq!(modes_logged(&hub, &chat.id), [], "the agent says it changed mode, and the hub doesn't");
    assert_eq!(next.settings, named("haiku", true, Level::Low));
}

/// A change of mode isn't logged, though no agent said it.
#[tokio::test]
async fn a_change_the_running_agent_refuses_is_refused_in_its_words_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    answering_first(&hub, &workspace.id, &asked, |request| {
        let WorkerRequest::AgentControl(asked) = request else { return None };
        let Control::Change(_) = asked.control else { return None };
        Some(Err(ApiError::new(ErrorCode::Worker, "Model 'not-a-model' not found")))
    });
    a_turn(&hub, &asked, &chat.id, Prompt::new("go"), None).await;
    let before = record(&hub, &chat.id);
    let everything = Settings { effort: Some(Effort::Low), ..in_mode(protocol::fixtures::plan_mode()) };
    let everything = Settings { model: Some(ModelName::named("not-a-model")), ..everything };

    let refused = hub.session_configure(chat.id.clone(), everything).await.unwrap_err();
    crash(&hub, &asked, &chat.id).await;
    let next = a_turn(&hub, &asked, &chat.id, Prompt::new("go on"), None).await;

    assert_eq!(refused.code, ErrorCode::Worker, "{refused:?}");
    assert!(refused.message.contains("not found"), "{refused:?}");
    assert_eq!(changes_asked(&asked, &chat.id).len(), 1, "the agent was asked");
    assert_eq!(record(&hub, &chat.id), before, "nothing was saved");
    assert_eq!(modes_logged(&hub, &chat.id), [], "nothing was logged");
    assert_eq!(next.settings, named("sonnet", false, Level::High), "the next launch has what the chat had");
}

/// A change made meanwhile doesn't go through the queue, which the waiting prompt holds. The stand-in holds setup until
/// the test lets it go, which only a test on more than one thread can do.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_made_while_a_prompt_waits_on_setup_is_answered_at_once_and_the_prompts_launch_is_given_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, _) = a_chat(&hub).await;
    let planning = in_mode(protocol::fixtures::plan_mode());
    let chat = hub.session_create(workspace.id.clone(), AgentKind::Claude, planning, None).await.unwrap();
    waiting::task::until(TIMEOUT, "the first setup to finish", || hub.setup_gates.lock().is_empty()).await;
    let (let_go, waiting) = std::sync::mpsc::channel::<()>();
    answering_first(&hub, &workspace.id, &asked, move |request| {
        let WorkerRequest::SetupWorkspace(_) = request else { return None };
        let held = tokio::task::block_in_place(|| waiting.recv_timeout(TIMEOUT * 2));
        let never = |_| ApiError::new(ErrorCode::Worker, "the test never let setup finish");
        Some(held.map(|()| WorkerResponse::SetupDone(SetupDone { code: Some(0) })).map_err(never))
    });
    hub.workspace_rerun_setup(workspace.id.clone()).await.unwrap();
    let (seq, _) = hub.session_prompt(chat.id.clone(), None, Prompt::new("go"), None).await.unwrap();

    let changing = hub.session_configure(chat.id.clone(), in_mode(protocol::fixtures::full_access()));
    let changed = tokio::time::timeout(TIMEOUT, changing).await.expect("the change waited for setup to finish");
    let setup_meanwhile = hub.store.get_workspace(&workspace.id).unwrap().setup;
    let launched_meanwhile = asked.launches(&chat.id).len();
    let_go.send(()).unwrap();
    let given = || asked.prompts_given(&chat.id).contains(&seq);
    waiting::task::until(TIMEOUT, "the prompt to be given once setup had finished", given).await;

    assert_eq!(changed.unwrap().mode, protocol::fixtures::full_access());
    assert_eq!(setup_meanwhile, SetupStatus::Running, "setup was still running as the change was answered");
    assert_eq!(launched_meanwhile, 0, "nothing was launched before setup finished");
    assert_eq!(asked.launches(&chat.id)[0].settings, named("sonnet", false, Level::High));
}
