use std::future::ready;

use protocol::client::ApiError;
use protocol::worker::link_settings::LinkSettings;
use protocol::worker::{AwsSet, GitCredentialSet, ToolServersSet};
use rrpc::{Context, HandlerResult};

use super::service::Service;

impl LinkSettings for Service {
    async fn set_git_credential(&self, cx: Context, set: GitCredentialSet) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(self.state.git_environment.set(set.credential).await)
    }

    fn set_tool_servers(
        &self,
        cx: Context,
        set: ToolServersSet,
    ) -> impl Future<Output = HandlerResult<Result<(), ApiError>>> {
        self.state.tools.proxy.set(set.servers);
        self.state.tools.set_catalog(set.roundhouse, || self.stop.connected());
        ready(cx.reply(Ok(())))
    }

    async fn set_aws_role(&self, cx: Context, set: AwsSet) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(self.state.aws.set(set.role).await)
    }
}
