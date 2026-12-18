use protocol::client::mcp_oauth::{
    Begin, Change, Clients, Finish, Finished, Manage, McpOAuth, Problem, Review, Started, Target,
};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ProjectId, ToolSignInId};
use rrpc::{Context, Error, HandlerResult};

use super::rpc::Service;
use crate::hub::Counted;

impl McpOAuth for Service {
    async fn clients(&self, cx: Context, project: ProjectId) -> HandlerResult<Clients> {
        let _count = Counted::request(&self.hub);
        self.access.authorize().map_err(|_| Error::Unauthorized)?;
        let result = self.hub.oauth_clients(project).await.map(Clients::List);
        cx.reply(outcome(result, Clients::Failed, Problem::ProjectMissing)?)
    }

    async fn inspect(&self, cx: Context, target: Target) -> HandlerResult<Review> {
        let _count = Counted::request(&self.hub);
        self.access.authorize().map_err(|_| Error::Unauthorized)?;
        cx.reply(outcome(self.hub.oauth_inspect(target).await, Review::Failed, Problem::CheckServer)?)
    }

    async fn begin(&self, cx: Context, request: Begin) -> HandlerResult<Started> {
        let _count = Counted::request(&self.hub);
        self.access.authorize().map_err(|_| Error::Unauthorized)?;
        let result = self.hub.oauth_begin(self.access.clone(), request).await;
        cx.reply(outcome(result, Started::Failed, Problem::CheckServer)?)
    }

    async fn finish(&self, cx: Context, request: Finish) -> HandlerResult<Finished> {
        let _count = Counted::request(&self.hub);
        self.access.authorize().map_err(|_| Error::Unauthorized)?;
        let result = self.hub.oauth_finish(&self.access, request).await;
        cx.reply(outcome(result, |why| Finished::Failed(why, None), Problem::StartAgain)?)
    }

    fn cancel(&self, cx: Context, id: ToolSignInId) -> impl Future<Output = HandlerResult<()>> {
        std::future::ready(self.access.authorize().map_err(|_| Error::Unauthorized).and_then(|()| {
            self.hub.oauth_cancel(&self.access, &id);
            cx.reply(())
        }))
    }

    async fn manage(&self, cx: Context, request: Manage) -> HandlerResult<Clients> {
        let _count = Counted::request(&self.hub);
        self.access.authorize().map_err(|_| Error::Unauthorized)?;
        let check = match request.change {
            Change::Rename(_) => Problem::CheckName,
            Change::Replace { .. } => Problem::CheckSecret,
            Change::Remove => Problem::Changed,
        };
        let result = self.hub.oauth_manage(self.access.clone(), request).await.map(Clients::List);
        cx.reply(outcome(result, Clients::Failed, check)?)
    }
}

fn outcome<T>(result: Result<T, ApiError>, failed: fn(Problem) -> T, invalid: Problem) -> rrpc::Result<T> {
    let code = match result {
        Ok(value) => return Ok(value),
        Err(e) => e.code,
    };
    match code {
        ErrorCode::InvalidRequest => Ok(failed(invalid)),
        ErrorCode::NotFound => Ok(failed(Problem::ProjectMissing)),
        ErrorCode::Conflict | ErrorCode::NameTaken => Ok(failed(Problem::Changed)),
        ErrorCode::Unauthorized => Err(Error::Unauthorized),
        ErrorCode::Unavailable => Err(Error::Unavailable),
        ErrorCode::Unsupported => Err(Error::Unsupported),
        ErrorCode::Internal
        | ErrorCode::Worker
        | ErrorCode::Unknown
        | ErrorCode::VersionMismatch
        | ErrorCode::NeedsForce => Err(Error::Internal),
    }
}
