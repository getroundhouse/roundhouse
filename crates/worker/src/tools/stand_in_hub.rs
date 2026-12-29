//! A hub that hands a test each call the worker's tools make, for the test to answer, over a connection in this
//! process.

use std::future::ready;

use protocol::client::ApiError;
use protocol::mcp;
use protocol::model::{RunId, SessionId};
use protocol::worker::agent_calls::AgentCalls;
use protocol::worker::aws::{SignedForAws, WorkloadIdentity};
use protocol::worker::computer::{Computer, Permission};
use protocol::worker::held_files::{HeldBytes, HeldFiles, NotHeld};
use protocol::worker::metrics::{Batch, Metrics, Receipt};
use protocol::worker::v7::WorkerToHub;
use protocol::worker::{
    AskForToolAccess, BrowserAnswer, ForwardMcp, ProxiedServer, RenewAgentLogin, RenewToolServer, RenewedLogin,
    ToolAccess, UseBrowser,
};
use rrpc::{Admission, Context, Error, Feed, HandlerResult};
use tokio::sync::{mpsc, oneshot, watch};

use super::HubCalls;
use crate::HubLinkV7;

pub(crate) struct Hub {
    heard: mpsc::UnboundedSender<Call>,
    calls: mpsc::UnboundedReceiver<Call>,
    links: watch::Sender<Option<HubLinkV7>>,
    /// Ends its connection when it's dropped.
    session: Option<test_worker::Loopback>,
}

pub(crate) struct Call {
    /// `None` for what the worker asks for itself.
    agent: Option<(SessionId, RunId)>,
    pub(crate) asked: Asked,
    reply: oneshot::Sender<Answered>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Asked {
    Mcp(ForwardMcp),
    Browser(UseBrowser),
    ToolServer(RenewToolServer),
    ToolAccess(AskForToolAccess),
    Login(RenewAgentLogin),
    Computer,
    SignForAws,
}

pub(crate) enum Answered {
    Mcp(mcp::Response),
    Browser(BrowserAnswer),
    ToolServer(ProxiedServer),
    ToolAccess(ToolAccess),
    Login(RenewedLogin),
    Computer(Permission),
    SignedForAws(SignedForAws),
    Refused(ApiError),
}

impl Answered {
    fn refusal(self) -> ApiError {
        let Self::Refused(why) = self else { of_another_kind() };
        why
    }
}

impl Call {
    /// The chat and run whose agent it's for.
    pub(crate) fn agent(&self) -> (&str, u64) {
        let (chat, run) = self.agent.as_ref().expect("a call for an agent");
        (chat.as_str(), run.get())
    }

    pub(crate) fn answer(self, answered: Answered) {
        // The worker can have stopped waiting.
        let _ = self.reply.send(answered);
    }
}

/// What a connection to a hub serves, and what's asked over it.
pub(crate) fn served() -> (rrpc::Router, mpsc::UnboundedReceiver<Call>) {
    let (heard, calls) = mpsc::unbounded_channel();
    (WorkerToHub::server(Serves(heard)), calls)
}

impl Hub {
    pub(crate) fn connected() -> (HubCalls, Self) {
        let (heard, calls) = mpsc::unbounded_channel();
        let (links, following) = watch::channel(None);
        let mut hub = Self { heard, calls, links, session: None };
        hub.reconnect();
        (HubCalls::new(following), hub)
    }

    /// Any call it hasn't answered is lost with the last connection.
    pub(crate) fn reconnect(&mut self) {
        self.disconnect();
        let session = test_worker::Loopback::to(WorkerToHub::server(Serves(self.heard.clone())));
        self.links.send_replace(Some(HubLinkV7::new(session.client(), || true)));
        self.session = Some(session);
    }

    pub(crate) fn disconnect(&mut self) {
        self.links.send_replace(None);
        self.session = None;
    }

    pub(crate) async fn next(&mut self) -> Call {
        waiting::task::for_signal("a call to the hub", self.calls.recv()).await.unwrap()
    }

    pub(crate) fn heard_nothing_more(&mut self) -> bool {
        self.calls.try_recv().is_err()
    }

    /// Answers every call as `answer` says for as long as the test runs, leaving one that it answers with `None`.
    pub(crate) fn answering(mut self, mut answer: impl FnMut(&Call) -> Option<Answered> + Send + 'static) {
        tokio::spawn(async move {
            // All of it, since its connection ends with it.
            let hub = &mut self;
            let mut unanswered = Vec::new();
            while let Some(call) = hub.calls.recv().await {
                match answer(&call) {
                    Some(answered) => call.answer(answered),
                    None => unanswered.push(call),
                }
            }
        });
    }
}

struct Serves(mpsc::UnboundedSender<Call>);

impl Serves {
    async fn ask(&self, chat: SessionId, run: RunId, asked: Asked) -> rrpc::Result<Answered> {
        self.answered(Some((chat, run)), asked).await
    }

    async fn answered(&self, agent: Option<(SessionId, RunId)>, asked: Asked) -> rrpc::Result<Answered> {
        let (reply, answered) = oneshot::channel();
        self.0.send(Call { agent, asked, reply }).map_err(|_| Error::Unavailable)?;
        answered.await.map_err(|_| Error::Unavailable)
    }
}

fn of_another_kind() -> ! {
    panic!("the test answered with another kind of answer than was asked for")
}

impl AgentCalls for Serves {
    async fn forward_mcp(
        &self,
        cx: Context,
        chat: SessionId,
        run: RunId,
        request: ForwardMcp,
    ) -> HandlerResult<Result<mcp::Response, ApiError>> {
        let answered = self.ask(chat, run, Asked::Mcp(request)).await?;
        cx.reply(if let Answered::Mcp(response) = answered { Ok(response) } else { Err(answered.refusal()) })
    }

    async fn use_browser(
        &self,
        cx: Context,
        chat: SessionId,
        run: RunId,
        request: UseBrowser,
    ) -> HandlerResult<Result<BrowserAnswer, ApiError>> {
        let answered = self.ask(chat, run, Asked::Browser(request)).await?;
        cx.reply(if let Answered::Browser(answer) = answered { Ok(answer) } else { Err(answered.refusal()) })
    }

    async fn renew_tool_server(
        &self,
        cx: Context,
        chat: SessionId,
        run: RunId,
        request: RenewToolServer,
    ) -> HandlerResult<Result<ProxiedServer, ApiError>> {
        let answered = self.ask(chat, run, Asked::ToolServer(request)).await?;
        cx.reply(if let Answered::ToolServer(server) = answered { Ok(server) } else { Err(answered.refusal()) })
    }

    async fn ask_for_tool_access(
        &self,
        cx: Context,
        chat: SessionId,
        run: RunId,
        request: AskForToolAccess,
    ) -> HandlerResult<Result<ToolAccess, ApiError>> {
        let answered = self.ask(chat, run, Asked::ToolAccess(request)).await?;
        cx.reply(if let Answered::ToolAccess(access) = answered { Ok(access) } else { Err(answered.refusal()) })
    }

    async fn renew_agent_login(
        &self,
        cx: Context,
        chat: SessionId,
        request: RenewAgentLogin,
    ) -> HandlerResult<Result<RenewedLogin, ApiError>> {
        let answered = self.ask(chat, request.run, Asked::Login(request)).await?;
        cx.reply(if let Answered::Login(login) = answered { Ok(login) } else { Err(answered.refusal()) })
    }
}

impl Computer for Serves {
    async fn allowed(&self, cx: Context, chat: SessionId, run: RunId) -> HandlerResult<Permission> {
        let Answered::Computer(permission) = self.ask(chat, run, Asked::Computer).await? else { of_another_kind() };
        cx.reply(permission)
    }
}

impl WorkloadIdentity for Serves {
    async fn sign_for_aws(&self, cx: Context) -> HandlerResult<Result<SignedForAws, ApiError>> {
        let answered = self.answered(None, Asked::SignForAws).await?;
        cx.reply(if let Answered::SignedForAws(signed) = answered { Ok(signed) } else { Err(answered.refusal()) })
    }
}

/// It holds none.
impl HeldFiles for Serves {
    fn read(
        &self,
        _cx: Context,
        _id: u64,
    ) -> impl Future<Output = rrpc::Result<Admission<Feed<HeldBytes, ()>, NotHeld>>> {
        ready(Ok(Admission::Refused(NotHeld::Withdrawn)))
    }
}

impl Metrics for Serves {
    fn record(&self, cx: Context, _batch: Batch) -> impl Future<Output = HandlerResult<Receipt>> {
        ready(cx.reply(Receipt::Committed))
    }
}
