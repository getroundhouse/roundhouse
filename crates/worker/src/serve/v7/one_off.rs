use protocol::client::ApiError;
use protocol::model::AgentAccount;
use protocol::prompt::Prompt;
use protocol::worker::one_off::{CheckTitle, OneOffs};
use protocol::worker::{AccountFor, TitleFor, TitleReply};
use rrpc::{Context, HandlerResult};

use super::super::agent;
use super::service::Service;

impl OneOffs for Service {
    async fn check_title(&self, cx: Context, request: CheckTitle) -> HandlerResult<Result<TitleReply, ApiError>> {
        cx.reply(agent::check_title(&self.state, request).await)
    }

    async fn title(&self, cx: Context, request: TitleFor) -> HandlerResult<Result<TitleReply, ApiError>> {
        cx.reply(self.title_for(request).await)
    }

    async fn account(&self, cx: Context, request: AccountFor) -> HandlerResult<Result<AgentAccount, ApiError>> {
        let AccountFor { cli_source, agent, login } = request;
        cx.reply(agent::account_for(&self.state, agent, cli_source, login).await)
    }
}

impl Service {
    async fn title_for(&self, request: TitleFor) -> Result<TitleReply, ApiError> {
        let TitleFor { cli_source, agent, prompt, images, login } = request;
        let images = self.fetch_any(images.as_ref()).await?.unwrap_or_default();
        agent::title_for(&self.state, agent, cli_source, &Prompt::carrying(prompt, images), login).await
    }
}
