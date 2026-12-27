use std::future::ready;
use std::time::Instant;

use protocol::computer::services::CommandExecutor;
use protocol::computer::{
    AbsolutePath, AccessId, ClientCommand, ClientTarget, CommandContext, CommandSpec, Refusal, Submission,
};
use protocol::model::DeviceId;
use rrpc::{Admission, Context, EventFeed, HandlerResult};
use rrpc_jobs::{Cancellation, Job, Jobs, Run};

use super::Host;
use crate::commands::Prepared;
use crate::{Commands, StatusFeed};

/// Answers the hub's calls over one connection, which has proved this computer is `device`.
pub(super) struct Answering {
    host: Host,
    device: DeviceId,
}

impl Answering {
    pub(super) fn new(host: Host, device: DeviceId) -> Self {
        Self { host, device }
    }

    /// Whether `target` is this computer under `access`, what the hub has now.
    fn stands(&self, access: Option<&AccessId>, target: &ClientTarget) -> Result<(), Refusal> {
        match access {
            _ if target.device != self.device => Err(Refusal::TargetChanged),
            None => Err(Refusal::AccessOff),
            Some(access) if *access != target.access => Err(Refusal::TargetChanged),
            Some(_) => Ok(()),
        }
    }

    fn current(&self, target: &ClientTarget) -> Result<(), Refusal> {
        self.stands(self.host.0.access.borrow().as_ref(), target)
    }

    /// Hold the switch only through registration. Once registered, taking access away cancels the job,
    /// including one waiting for a thread to start its process.
    pub(super) fn launch(
        &self,
        target: &ClientTarget,
        prepared: Prepared,
        until: Instant,
    ) -> rrpc::Result<Result<(), Refusal>> {
        let access = self.host.0.access.borrow();
        if let Err(refusal) = self.stands(access.as_ref(), target) {
            return Ok(Err(refusal));
        }
        self.commands().launch(prepared, until).map(Ok)
    }

    fn commands(&self) -> &Commands {
        &self.host.0.commands
    }
}

impl CommandExecutor for Answering {
    async fn resolve_folder(
        &self,
        cx: Context,
        target: ClientTarget,
        cwd: Option<String>,
    ) -> HandlerResult<Result<AbsolutePath, Refusal>> {
        if let Err(refusal) = self.current(&target) {
            return cx.reply(Err(refusal));
        }
        let folder = self.commands().resolve_folder(cwd.as_deref()).await;
        cx.reply(self.current(&target).and(folder))
    }

    async fn start(
        &self,
        cx: Context,
        ctx: CommandContext,
        job: Job<ClientCommand>,
        spec: CommandSpec,
    ) -> HandlerResult<Result<Submission<ClientCommand>, Refusal>> {
        if let Err(refusal) = self.current(&ctx.target) {
            return cx.reply(Err(refusal));
        }
        let prepare = self.commands().prepare(&ctx, job, spec);
        let until = cx.deadline();
        let prepared = match tokio::time::timeout_at(until.into(), prepare).await {
            Ok(result) => result?,
            Err(_) => return cx.reply(Err(Refusal::Expired)),
        };
        match prepared {
            Err(refusal) => return cx.reply(Err(refusal)),
            Ok(Some(prepared)) => {
                if let Err(refusal) = self.launch(&ctx.target, prepared, until)? {
                    return cx.reply(Err(refusal));
                }
            }
            Ok(None) => {}
        }
        cx.reply(Ok(self.commands().reply(job).await?))
    }
}

impl Jobs for Answering {
    fn status(&self, _cx: Context, run: Run) -> impl Future<Output = rrpc::Result<StatusFeed>> {
        ready(self.commands().jobs().status_feed(&run))
    }

    fn output(
        &self,
        _cx: Context,
        _run: Run,
    ) -> impl Future<Output = rrpc::Result<Admission<EventFeed<Vec<u8>, u64>, rrpc_jobs::Refusal>>> {
        ready(Ok(Admission::Refused(rrpc_jobs::Refusal::UnknownOrExpired)))
    }

    fn cancel(&self, cx: Context, run: Run) -> impl Future<Output = HandlerResult<Cancellation>> {
        let cancelled = self.commands().jobs().cancel(&run);
        ready(cancelled.and_then(|cancelled| cx.reply(cancelled)))
    }
}
