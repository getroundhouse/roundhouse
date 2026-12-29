use protocol::client::aws::{Aws, SaveAwsRole};
use protocol::client::machines::SaveResult;
use rrpc::{Context, HandlerResult};

use super::rpc::Service;
use crate::hub::Edit;

impl Aws for Service {
    async fn save_role(&self, cx: Context, save: SaveAwsRole) -> HandlerResult<SaveResult> {
        let edit = Edit::new(&self.hub, &self.access, cx.deadline())?;
        cx.reply(edit.save_aws_role(save).await?)
    }
}
