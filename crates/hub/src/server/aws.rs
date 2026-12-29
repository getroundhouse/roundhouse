use protocol::client::aws::{Aws, RoleTest, SaveAwsRole};
use protocol::client::machines::SaveResult;
use protocol::model::ProjectId;
use rrpc::{Context, HandlerResult};

use super::lists::failure;
use super::rpc::Service;
use crate::hub::Edit;

impl Aws for Service {
    async fn save_role(&self, cx: Context, save: SaveAwsRole) -> HandlerResult<SaveResult> {
        let edit = Edit::new(&self.hub, &self.access, cx.deadline())?;
        cx.reply(edit.save_aws_role(save).await?)
    }

    async fn test_role(&self, cx: Context, project: ProjectId) -> HandlerResult<RoleTest> {
        let answer = self.read_until(cx.deadline(), self.hub.test_aws_role(project)).await?;
        cx.reply(answer.map_err(|e| failure(e.code))?)
    }
}
