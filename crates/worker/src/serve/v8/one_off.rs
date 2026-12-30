use protocol::client::ApiError;
use protocol::model::AgentAccount;
use protocol::worker::one_off::{CheckTitle, OneOffs};
use protocol::worker::{AccountFor, TitleReply};
use rrpc::{Context, HandlerResult};

use super::super::agent;
use super::service::Service;

impl OneOffs for Service {
    async fn check_title(&self, cx: Context, request: CheckTitle) -> HandlerResult<Result<TitleReply, ApiError>> {
        let images = match self.fetch_any(request.images.as_ref()).await {
            Ok(images) => images.unwrap_or_default(),
            Err(error) => return cx.reply(Err(error)),
        };
        cx.reply(agent::check_title(&self.state, request, images).await)
    }

    async fn account(&self, cx: Context, request: AccountFor) -> HandlerResult<Result<AgentAccount, ApiError>> {
        let AccountFor { cli_source, agent, login } = request;
        cx.reply(agent::account_for(&self.state, agent, cli_source, login).await)
    }
}
