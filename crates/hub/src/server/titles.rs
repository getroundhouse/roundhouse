use protocol::client::ErrorCode;
use protocol::client::titles::RenameRefusal;
use protocol::model::{Title, TitleError};
use rrpc::{Context, Error, HandlerResult};

use super::lists::failure;
use super::rpc::Service;
use crate::store::TitleTarget;

impl Service {
    pub(super) async fn rename_title(
        &self,
        cx: Context,
        target: TitleTarget,
        text: &str,
    ) -> HandlerResult<Result<(), RenameRefusal>> {
        self.access.registered()?;
        let title = match Title::typed(text) {
            Ok(title) => title,
            Err(TitleError::Empty) => return cx.reply(Err(RenameRefusal::EmptyTitle)),
            Err(TitleError::TooLong { most }) => {
                let maximum = u32::try_from(most).map_err(|_| Error::Internal)?;
                return cx.reply(Err(RenameRefusal::TitleTooLong { maximum }));
            }
        };
        // Keeps the real rRPC command ticket open before applying so tests see cancellations.
        #[cfg(feature = "testing")]
        if matches!(target, TitleTarget::Workspace(_)) {
            self.wait_reply("Workspaces.rename").await;
        }
        match self.hub.rename_title(self.access.clone(), cx.deadline(), target, title).await {
            Ok(Some(())) => cx.reply(Ok(())),
            Ok(None) => Err(Error::Timeout),
            Err(e) if e.code == ErrorCode::NotFound => cx.reply(Err(RenameRefusal::Missing)),
            Err(e) => Err(failure(e.code)),
        }
    }
}
