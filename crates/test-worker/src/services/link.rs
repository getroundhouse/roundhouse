use std::future::{Future, ready};
use std::num::NonZeroU16;

use protocol::Build;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentAccount, SessionId};
use protocol::provider::machines::GithubCredentials;
use protocol::worker::connection::{StopOutcome, Worker};
use protocol::worker::link_settings::LinkSettings;
use protocol::worker::one_off::{AccountFor, CheckTitle, OneOffs, TitleFor, TitleReply};
use protocol::worker::preflight::{ModelDiscovery, ModelDiscoveryRequest, ModelDiscoverySubmission, Preflight};
use protocol::worker::preparation::{ChatPreparation, Preparation, PrepareRefusal};
use protocol::worker::tool_proxy::{ListenOutcome, ToolProxy};
use protocol::worker::{AwsSet, GitCredentialSet, ReadToolFiles, ToolFiles, ToolServersSet};
use rrpc::{Admission, Context, Error, EventFeed, Feed, HandlerResult};
use rrpc_jobs::{Cancellation, Job, Jobs, Refusal, Report, Run};

use crate::calls::calls;
use crate::handle::WorkerState;
use crate::serve::Serves;

/// Where it serves its tools unless the hub remembers another.
const TOOLS_PORT: NonZeroU16 = NonZeroU16::new(4100).expect("not zero");

calls! {
    BuildAsked => String,
    GitCredentialSet => (),
    ToolServersSet => (),
    AwsSet => (),
    TitleFor => TitleReply,
    CheckTitle => TitleReply,
    AccountFor => AgentAccount,
    ReadToolFiles => ToolFiles,
}

/// The first thing the hub asks of a worker, before it uses it.
#[derive(Clone)]
pub struct BuildAsked;

impl Worker for Serves {
    async fn build(&self, cx: Context) -> HandlerResult<String> {
        // Without one, the build of a test's hub, which ends a worker of any other once nothing's at work.
        let own = |worker: &mut WorkerState, _| {
            Ok(worker.build.clone().unwrap_or_else(|| Build::UNSTAMPED.version().to_string()))
        };
        cx.reply(self.worker.answer(BuildAsked, own).await.map_err(|_| Error::Unavailable)?)
    }

    fn bind_github(&self, cx: Context, _: GithubCredentials) -> impl Future<Output = HandlerResult<()>> {
        ready(cx.reply(()))
    }

    fn shutdown(&self, cx: Context) -> impl Future<Output = HandlerResult<StopOutcome>> {
        self.stopping.notify_one();
        ready(cx.reply(StopOutcome::Stopping))
    }
}

impl LinkSettings for Serves {
    async fn set_git_credential(&self, cx: Context, set: GitCredentialSet) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(self.worker.answer(set, |_, _| Ok(())).await)
    }

    async fn set_tool_servers(&self, cx: Context, set: ToolServersSet) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(self.worker.answer(set, |_, _| Ok(())).await)
    }

    async fn set_aws_role(&self, cx: Context, set: AwsSet) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(self.worker.answer(set, |_, _| Ok(())).await)
    }
}

impl ToolProxy for Serves {
    fn listen(&self, cx: Context, preferred: Option<NonZeroU16>) -> impl Future<Output = HandlerResult<ListenOutcome>> {
        ready(cx.reply(ListenOutcome::Listening(preferred.unwrap_or(TOOLS_PORT))))
    }

    async fn files(&self, _: Context, request: ReadToolFiles) -> rrpc::Result<Feed<Result<ToolFiles, ApiError>, ()>> {
        let refused = || ApiError::new(ErrorCode::Unsupported, "tool files not scripted");
        Ok(Feed::new(self.worker.answer(request, |_, _| Err(refused())).await, 0))
    }
}

impl Preparation for Serves {
    fn prepare(
        &self,
        cx: Context,
        session: SessionId,
        chat: ChatPreparation,
    ) -> impl Future<Output = HandlerResult<Result<(), PrepareRefusal>>> {
        let prepared = self.worker.prepare(&self.chats, session, chat).map_err(|error| {
            if error == rrpc::Error::Disconnected { PrepareRefusal::Superseded } else { PrepareRefusal::Stopping }
        });
        ready(cx.reply(prepared))
    }
}

impl OneOffs for Serves {
    async fn check_title(&self, cx: Context, request: CheckTitle) -> HandlerResult<Result<TitleReply, ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(TitleReply { title: String::new() })).await)
    }

    async fn title(&self, cx: Context, request: TitleFor) -> HandlerResult<Result<TitleReply, ApiError>> {
        if let Some(held) = &request.images {
            match self.fetch(held).await {
                Ok(images) => self.worker.state.lock().title_images.push(images),
                Err(error) => return cx.reply(Err(error)),
            }
        }
        let answer = self.worker.answer(request, |worker, asked| {
            let titled = worker.scripted.as_ref().and_then(|agents| agents.title_for(&asked));
            titled.unwrap_or_else(|| Ok(TitleReply { title: String::new() }))
        });
        cx.reply(answer.await)
    }

    async fn account(&self, cx: Context, request: AccountFor) -> HandlerResult<Result<AgentAccount, ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(AgentAccount::default())).await)
    }
}

impl Preflight for Serves {
    fn start_models(
        &self,
        cx: Context,
        _: Job<ModelDiscovery>,
        _: ModelDiscoveryRequest,
    ) -> impl Future<Output = HandlerResult<ModelDiscoverySubmission>> {
        ready(cx.reply(ModelDiscoverySubmission::Unsupported))
    }
}

/// It takes no job.
impl Jobs for Serves {
    fn status(
        &self,
        _: Context,
        _: Run,
    ) -> impl Future<Output = rrpc::Result<Admission<Feed<Report, Report>, Refusal>>> {
        ready(Ok(Admission::Refused(Refusal::UnknownOrExpired)))
    }

    fn output(
        &self,
        _: Context,
        _: Run,
    ) -> impl Future<Output = rrpc::Result<Admission<EventFeed<Vec<u8>, u64>, Refusal>>> {
        ready(Ok(Admission::Refused(Refusal::UnknownOrExpired)))
    }

    fn cancel(&self, _: Context, _: Run) -> impl Future<Output = HandlerResult<Cancellation>> {
        ready(Err(rrpc::Error::Unavailable))
    }
}
