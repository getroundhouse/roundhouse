use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Settings;
use protocol::capability::setup::ServerName;
use protocol::client::chat_controls::{
    Answer, ChatControlState, ChatControls, GoalChange, ModelPick, MoveRefusal, RestartRefusal,
};
use protocol::client::chat_drafts::{ChatDrafts, KeptDecision, KeptDraft};
use protocol::client::chats::ChatRefusal;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    AccountId, AgentKind, ApprovalId, ChatId, ClientRequestId, DecisionDraft, DraftToKeep, Rev, RunId, StoppedBy,
};
use rrpc::{Context, HandlerResult, Message};

use super::prompts::Asked;
use super::rpc::Service;
use super::watch_rows::replacement;
use crate::hub::Counted;
use crate::retries::digest;
use crate::store::operations::Operation;

fn refusal<T>(result: Result<T, ApiError>) -> rrpc::Result<Result<T, ChatRefusal>> {
    Ok(match result {
        Ok(saved) => Ok(saved),
        Err(e) => Err(match e.code {
            ErrorCode::NotFound => ChatRefusal::Missing(e.message),
            ErrorCode::InvalidRequest => ChatRefusal::Invalid(e.message),
            ErrorCode::Conflict | ErrorCode::NeedsForce | ErrorCode::Worker => ChatRefusal::Conflict(e.message),
            ErrorCode::Unsupported => ChatRefusal::Unsupported(e.message),
            ErrorCode::Unauthorized
            | ErrorCode::VersionMismatch
            | ErrorCode::NameTaken
            | ErrorCode::Unavailable
            | ErrorCode::Internal
            | ErrorCode::Unknown => return Err(super::lists::failure(e.code)),
        }),
    })
}
impl ChatControls for Service {
    async fn state(&self, cx: Context, id: ChatId) -> rrpc::Result<rrpc::Feed<ChatControlState, ChatControlState>> {
        let key = id.clone();
        let hub = self.hub.clone();
        self.watch_rows(
            cx,
            move |store| store.watch_chat(&key),
            move |store, scan| {
                let (memory, agents, stream) = hub.scheduling_facts(&id);
                store.control_state(scan, &id, &memory, &agents, stream)?.ok_or(crate::store::StoreError::ChatGone)
            },
            replacement,
        )
        .await
    }

    async fn choose_model(&self, cx: Context, id: ChatId, pick: ModelPick) -> HandlerResult<Result<Rev, ChatRefusal>> {
        self.edit_chat(cx, self.hub.choose_model(id, pick)).await
    }

    async fn set_mode(
        &self,
        cx: Context,
        id: ChatId,
        agent: AgentKind,
        mode: ApprovalMode,
    ) -> HandlerResult<Result<Rev, ChatRefusal>> {
        self.edit_chat(cx, async {
            let change = Settings { mode: Some(mode), ..Settings::default() };
            self.hub.configure_chat(id.clone(), agent, change, None).await?;
            self.hub
                .blocking(move |store| {
                    let rev = store.chat(&id)?.rev;
                    // A draft can advance the revision between the scheduler's commit and this read.
                    store.chat_changed(&id);
                    Ok(rev)
                })
                .await
        })
        .await
    }

    async fn change_goal(&self, cx: Context, id: ChatId, change: GoalChange) -> HandlerResult<Result<(), ChatRefusal>> {
        self.edit_chat(cx, async {
            self.hub.scheduler(&id).await?.change_goal(change).await?;
            Ok(())
        })
        .await
    }

    async fn reload_tool_server(
        &self,
        cx: Context,
        id: ChatId,
        server: ServerName,
    ) -> HandlerResult<Result<(), ChatRefusal>> {
        self.edit_chat(cx, async {
            let chat = self.hub.scheduler(&id).await?;
            self.hub.reload_tool_server(&chat, &server).await
        })
        .await
    }

    async fn stop(&self, cx: Context, chat: ChatId) -> Asked<()> {
        self.ask(cx, self.hub.stop_chat(chat, StoppedBy::Person)).await
    }

    async fn assign_account(
        &self,
        cx: Context,
        id: ChatId,
        account: AccountId,
        interrupt: Option<RunId>,
    ) -> HandlerResult<Result<(), MoveRefusal>> {
        let _count = Counted::request(&self.hub);
        self.access.registered()?;
        let outcome = self.hub.assign_account(id, account, interrupt).await;
        self.access.authorize()?;
        cx.reply(match refusal(outcome)? {
            Ok(Some(run)) => Err(MoveRefusal::Interrupts(run)),
            Ok(None) => Ok(()),
            Err(reason) => Err(MoveRefusal::Refused(reason)),
        })
    }

    async fn answer_approval(&self, cx: Context, answer: Answer) -> HandlerResult<Result<(), ChatRefusal>> {
        let Answer { id, approval, decision } = answer;
        self.edit_chat(cx, async {
            let chat = self.hub.scheduler(&id).await?;
            chat.decide(approval, decision).await?;
            Ok(())
        })
        .await
    }

    async fn restart(
        &self,
        cx: Context,
        id: ChatId,
        run: RunId,
        force: bool,
    ) -> HandlerResult<Result<(), RestartRefusal>> {
        let _count = Counted::request(&self.hub);
        self.access.registered()?;
        let outcome = self.hub.restart_agent(id, run, force).await;
        self.access.authorize()?;
        cx.reply(match refusal(outcome)? {
            Ok(Some((turn, background))) => Err(RestartRefusal::Interrupts { turn, background }),
            Ok(None) => Ok(()),
            Err(reason) => Err(RestartRefusal::Refused(reason)),
        })
    }
}
impl ChatDrafts for Service {
    async fn composer(&self, cx: Context, id: ChatId) -> rrpc::Result<rrpc::Feed<KeptDraft, KeptDraft>> {
        let key = id.clone();
        self.watch_rows(
            cx,
            move |store| store.watch_composer(&key),
            move |store, scan| store.composer_draft(scan, &id),
            replacement,
        )
        .await
    }

    async fn decision(
        &self,
        cx: Context,
        id: ChatId,
        approval: ApprovalId,
    ) -> rrpc::Result<rrpc::Feed<KeptDecision, KeptDecision>> {
        let key = id.clone();
        self.watch_rows(
            cx,
            move |store| store.watch_decision(&key),
            move |store, scan| store.decision_for(scan, &id, &approval),
            |before, after| (before.open != after.open || before.draft != after.draft).then(|| after.clone()),
        )
        .await
    }

    async fn save_composer(
        &self,
        cx: Context,
        id: ChatId,
        request: ClientRequestId,
        draft: DraftToKeep,
        typed_at_ms: i64,
    ) -> HandlerResult<Result<KeptDraft, ChatRefusal>> {
        let method = cx.method().name;
        self.edit_chat(cx, async {
            let operation = self.draft_operation(method, &request, &(&id, &draft, typed_at_ms))?;
            let save = self.hub.committing(move |store| store.set_draft(&id, &draft, Some(typed_at_ms)));
            Ok(operation.run(save).await?.0)
        })
        .await
    }

    async fn save_decision(
        &self,
        cx: Context,
        id: ChatId,
        request: ClientRequestId,
        approval: ApprovalId,
        draft: Option<DecisionDraft>,
    ) -> HandlerResult<Result<KeptDecision, ChatRefusal>> {
        let method = cx.method().name;
        self.edit_chat(cx, async {
            if draft.as_ref().is_some_and(|d| d.approval_id != approval) {
                return Err(ApiError::new(ErrorCode::InvalidRequest, "draft is for another approval"));
            }
            let operation = self.draft_operation(method, &request, &(&id, &approval, &draft))?;
            let save = self.hub.committing(move |store| store.set_decision_draft(&id, &approval, draft.as_ref()));
            Ok(operation.run(save).await?.0)
        })
        .await
    }
}
impl Service {
    fn draft_operation(
        &self,
        method: &str,
        request: &ClientRequestId,
        input: &impl serde::Serialize,
    ) -> Result<Operation, ApiError> {
        if request.as_str().is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "an operation needs a nonempty ID"));
        }
        Ok(Operation::new(digest(&(&self.access.key, method, request))?, digest(input)?))
    }

    pub(super) async fn edit_chat<T: Message>(
        &self,
        cx: Context,
        edit: impl Future<Output = Result<T, ApiError>>,
    ) -> HandlerResult<Result<T, ChatRefusal>> {
        let _count = Counted::request(&self.hub);
        self.access.registered()?;
        let result = edit.await;
        self.access.authorize()?;
        cx.reply(refusal(result)?)
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::chat_controls::{ChatControlsClient, GoalChange};
    use protocol::client::chats::ChatsClient;
    use protocol::client::prompts::PromptsClient;
    use protocol::client::voice::VoiceClient;
    use protocol::event::TurnOutcome;
    use protocol::fixtures::{pull_request_wait, request_failed};
    use protocol::model::{ChatId, Ending, FollowEnd, ReplyPlace, RunId, SettledBy, SpokenThrough};
    use protocol::prompt::PromptFrom;
    use protocol::worker::executions::{Execution, WorkerEvent};
    use tokio::runtime::Handle;

    use crate::hub::tests::{hub_describing, hub_in};
    use crate::store::tests::turn_ended;

    #[tokio::test]
    async fn an_unrecognized_goal_cannot_be_cleared() {
        use protocol::capability::turns::{GoalStatus, GoalTarget};

        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let controls = ChatControlsClient::new(hub.seven_for_test("desktop", Handle::current()));
        let target =
            GoalTarget { created_at: Some(12), objective: "Check the build".into(), status: GoalStatus::Unknown };
        let change = GoalChange::Clear { target };
        let refused = controls.change_goal("s".into(), change).await.unwrap().unwrap_err();
        assert_eq!(refused, super::ChatRefusal::Unsupported("unknown goal status".into()));
    }

    #[tokio::test]
    async fn two_devices_retrying_one_failed_reply_send_only_one_prompt() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_describing(dir.path(), vec![hub_scheduling::testing::claude()]);
        let id = ChatId::from("s");
        let store = hub.store();
        store.meets_its_worker("s");
        store.append(&id, None, &request_failed("limited", None)).unwrap();
        let mut failed = turn_ended(TurnOutcome::Error);
        let WorkerEvent::TurnEnded { end, .. } = &mut failed else { unreachable!() };
        end.request_failed = true;
        store.hears("s", failed);
        store.hears("s", WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())));
        let reply = store.reply_seq(&id);

        let desktop = PromptsClient::new(hub.seven_for_test("desktop", Handle::current()));
        let phone = PromptsClient::new(hub.seven_for_test("phone", Handle::current()));
        let retry = async |client: &PromptsClient| client.retry_fresh(id.clone(), reply).await.unwrap();
        let (first, second) = tokio::join!(retry(&desktop), retry(&phone));
        let ((Ok(()), Err(refused)) | (Err(refused), Ok(()))) = (first, second) else {
            panic!("expected one retry and one refusal")
        };
        assert!(matches!(refused, super::ChatRefusal::Conflict(_)));
        let saved = store.saved_schedule(&id).unwrap();
        assert_eq!(saved.queue.len(), 1);
        assert_eq!(saved.queue[0].from, PromptFrom::FreshContext);
    }

    #[tokio::test]
    async fn calling_off_one_follow_twice_leaves_the_other_open() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = ChatsClient::new(hub.seven_for_test("desktop", Handle::current()));
        for id in ["first", "other"] {
            hub.store().start_follow(&pull_request_wait(id)).unwrap();
        }
        for _ in 0..2 {
            client.cancel_follow("s".into(), "first".into()).await.unwrap().unwrap();
        }
        let ended = hub.store().follow(&"first".into()).unwrap().ended.unwrap();
        assert_eq!(ended.how, FollowEnd::CalledOffByPerson);
        assert!(hub.store().follow(&"other".into()).unwrap().ended.is_none());
    }

    #[tokio::test]
    async fn even_a_forced_restart_of_a_different_run_leaves_the_current_one_alone() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = ChatControlsClient::new(hub.seven_for_test("desktop", Handle::current()));
        let id = ChatId::from("s");
        hub.store().meets_its_worker("s");
        let before = hub.store().saved_schedule(&id).unwrap();
        client.restart(id.clone(), RunId::new(9), true).await.unwrap().unwrap();
        assert_eq!(hub.store().saved_schedule(&id).unwrap(), before);
    }

    #[tokio::test]
    async fn only_the_speaking_device_can_report_progress_but_either_can_end_the_conversation() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = |device| VoiceClient::new(hub.seven_for_test(device, Handle::current()));
        let (here, away) = (client("desktop"), client("phone"));
        let id = protocol::model::ChatId::from("s");
        here.start(id.clone()).await.unwrap().unwrap();
        let through = ReplyPlace { block: 0, through: 3 };
        let reading = SpokenThrough { message: "second".into(), through };

        let denied = away.speaking(id.clone(), reading.clone()).await.unwrap();
        assert!(matches!(denied, Err(super::ChatRefusal::Conflict(_))));
        here.heard(id.clone(), "first".into(), Ending::ToTheEnd).await.unwrap().unwrap();
        here.speaking(id.clone(), reading.clone()).await.unwrap().unwrap();
        here.start(id.clone()).await.unwrap().unwrap();
        assert!(hub.store().reply_heard(&id, &"second".into()).unwrap().is_none());
        away.start(id.clone()).await.unwrap().unwrap();
        let late = here.speaking(id.clone(), reading).await.unwrap();
        assert!(matches!(late, Err(super::ChatRefusal::Conflict(_))));
        here.end(id.clone()).await.unwrap().unwrap();
        assert!(away.active().snapshot().await.unwrap().chats.is_empty());

        let first = hub.store().reply_heard(&id, &"first".into()).unwrap().unwrap();
        assert_eq!((first.ending, first.settled_by), (Ending::ToTheEnd, SettledBy::Device));
        let second = hub.store().reply_heard(&id, &"second".into()).unwrap().unwrap();
        assert_eq!((second.ending, second.settled_by), (Ending::Stopped { through }, SettledBy::Hub));
    }
}
