use std::path::Path;

use protocol::client::ApiError;
use protocol::model::FilePatched;
use protocol::worker::worktree_writes::WorktreeWrites;
use protocol::worker::{AttachmentWrite, AttachmentWritten, FilePatch};
use rrpc::{Context, HandlerResult};

use super::service::Service;
use super::worktree_reads::off_thread;
use crate::{attachments, files};

impl WorktreeWrites for Service {
    async fn patch(&self, cx: Context, request: FilePatch) -> HandlerResult<Result<FilePatched, ApiError>> {
        let FilePatch { path, file, patch: hunks, made_from } = request;
        let saved = async {
            let hunks = self.fetch(&hunks).await?;
            let _alone = self.state.patch_lock.lock().await;
            files::patch(Path::new(&path), file, &hunks, &made_from).await
        };
        cx.reply(saved.await)
    }

    async fn attach(
        &self,
        cx: Context,
        request: AttachmentWrite,
    ) -> HandlerResult<Result<AttachmentWritten, ApiError>> {
        let AttachmentWrite { path, name, data } = request;
        let written = async {
            let data = self.fetch(&data).await?;
            let writing = move || attachments::write(Path::new(&path), &name, data.as_slice());
            let written = off_thread("writing an attachment", writing).await?;
            Ok(AttachmentWritten { path: written.to_string_lossy().into_owned() })
        };
        cx.reply(written.await)
    }
}
