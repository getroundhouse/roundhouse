use protocol::client::ApiError;
use protocol::worker::base_images::BaseImages;
use protocol::worker::{BaseImagePrepared, ImageScriptEnded, PrepareBaseImage, RunImageScript};
use rrpc::{Context, HandlerResult};

use super::super::scripts;
use super::service::Service;

impl BaseImages for Service {
    async fn prepare(
        &self,
        cx: Context,
        request: PrepareBaseImage,
    ) -> HandlerResult<Result<BaseImagePrepared, ApiError>> {
        cx.reply(scripts::prepare_base_image(&self.state, request).await)
    }

    async fn run_script(
        &self,
        cx: Context,
        request: RunImageScript,
    ) -> HandlerResult<Result<ImageScriptEnded, ApiError>> {
        cx.reply(scripts::run_image(&self.state, &request.script).await)
    }
}
