use protocol::attachment::MAX_BYTES_PER_FRAME;
use protocol::client::{ApiError, ErrorCode};
use protocol::worker::{ReadToolFiles, ToolFile, ToolFileKind, ToolFiles};

use super::super::Tools;
use super::reading::{Limits, read};

impl Tools {
    pub(crate) async fn read_files(&self, request: ReadToolFiles) -> Result<ToolFiles, ApiError> {
        let worktree = self
            .asks
            .tool_worktree(&request)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "this worker has no such pending tool call"))?;
        let paths = request.paths;
        let files = match request.kind {
            ToolFileKind::Required => read(&worktree, paths, Limits::OF_A_START)
                .await
                .map_err(|why| ApiError::new(ErrorCode::InvalidRequest, why))?,
            ToolFileKind::AvailableMedia => tokio::task::spawn_blocking(move || {
                let mut left = MAX_BYTES_PER_FRAME;
                paths
                    .into_iter()
                    .filter_map(|path| {
                        let contents = crate::images::attachment(&worktree, &path, &mut left)?;
                        Some(ToolFile { path, contents })
                    })
                    .collect()
            })
            .await
            .map_err(|e| ApiError::new(ErrorCode::Worker, format!("couldn't read the files: {e}")))?,
            ToolFileKind::Unknown => return Err(ApiError::new(ErrorCode::Unsupported, "unknown tool file kind")),
        };
        Ok(ToolFiles { files })
    }
}
