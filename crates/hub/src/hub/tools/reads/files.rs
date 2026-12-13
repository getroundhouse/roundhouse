use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, ChangedFileAt, ChangedFilesPage, CommitId, Session, WorkspaceStatus,
};
use protocol::worker::reads::{
    DiffPage, DiffRead, FileRead, Machine, PatchRead, ReadWorkspaceDiff, TARGET_ANSWER_BYTES, WorkspaceDiffRead,
};
use protocol::worker::{ListChangedFiles, ListChangedFilesAt, SummarizeChanges};
use tokio::time::{Instant, timeout_at};

use crate::hub::Hub;
use crate::hub::observations::WorkspaceChanges;
use crate::hub::ready::ReadyWorktree;

// Leave the caller time to serialize the answer before its CLI times out.
const DEADLINE: Duration = Duration::from_secs(40);

impl Hub {
    pub(in crate::hub::tools) async fn agent_diff(
        self: &Arc<Self>,
        caller: &Session,
        ask: ReadWorkspaceDiff,
    ) -> Result<WorkspaceDiffRead, ApiError> {
        let until = Instant::now() + DEADLINE;
        let w = self.project_target(&caller.workspace_id, &ask.workspace).await?;
        match w.status {
            WorkspaceStatus::Ready => {}
            WorkspaceStatus::Archived => return Ok(WorkspaceDiffRead::Archived { branch: w.branch }),
            WorkspaceStatus::Creating => return Ok(WorkspaceDiffRead::Creating),
            WorkspaceStatus::Archiving => return Ok(WorkspaceDiffRead::Archiving),
            WorkspaceStatus::Restoring => return Ok(WorkspaceDiffRead::Restoring),
            WorkspaceStatus::Unknown => return Ok(WorkspaceDiffRead::Unknown),
        }
        if !ask.valid_position() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "Use the previous position with the same paths."));
        }
        let base = w.base_ref.clone().unwrap_or_else(|| "HEAD".to_owned());
        let hub = self.clone();
        let id = w.id.clone();
        // Dropping a half-finished worker launch would strand the worktree. Only time out the wait.
        let starting = tokio::spawn(async move { hub.ready_worktree(&id).await });
        let ready = match timeout_at(until, starting).await {
            Ok(Ok(Ok(ready))) => ready,
            Ok(Ok(Err(e))) if !self.is_disconnected(&w.id) && e.code != ErrorCode::Unavailable => return Err(e),
            Ok(Err(e)) => return Err(crate::error::internal(e.to_string())),
            _ => return Ok(self.cached_diff(&ask, base)),
        };
        let observed = self.now_ms();
        let request = SummarizeChanges { path: ready.path().to_owned(), base_ref: w.base_ref };
        let Ok(result) = timeout_at(until, ready.link().call(request)).await else {
            return Ok(self.cached_diff(&ask, base));
        };
        self.live_diff(&ready, &ask, base, result?, observed, until).await
    }

    async fn live_diff(
        &self,
        ready: &ReadyWorktree,
        ask: &ReadWorkspaceDiff,
        base: String,
        summary: ChangeSummary,
        observed: i64,
        until: Instant,
    ) -> Result<WorkspaceDiffRead, ApiError> {
        if changed_base(ask, &summary.base_commit) {
            return Ok(WorkspaceDiffRead::BaseChanged);
        }
        let mut page = page_info(&summary, observed);
        let mut files = summary.files;
        let mut left = summary.left_out;
        if let Some((at, count)) = ask.listed_at() {
            let next = timeout_at(until, more(ready, at, count)).await;
            let Ok(next) = next else { return Ok(self.cached_diff(ask, base)) };
            let next = next?;
            if next.base_commit != page.base_commit {
                return Ok(WorkspaceDiffRead::BaseChanged);
            }
            files = next.files;
            left = next.left_out;
        }
        if ask.paths.is_empty() {
            page.remaining = left;
            page.files = files.into_iter().map(|file| entry(file, None, PatchRead::TooLarge)).collect();
            if ask.after.is_some() || left > 0 || minimum_size(&page.files) > TARGET_ANSWER_BYTES {
                return Ok(answer(ask, base, None, Some(page)));
            }
        } else {
            let mut selected = Selection::new(ask);
            let mut previous = None;
            loop {
                if files.is_empty() && left > 0 {
                    return Ok(self.cached_diff(ask, base));
                }
                for file in files {
                    previous = Some(file.position_after(previous.as_ref()));
                    selected.add(file);
                }
                if left == 0 {
                    break;
                }
                let Some((at, count)) = previous.clone() else { return Ok(self.cached_diff(ask, base)) };
                let Ok(next) = timeout_at(until, more(ready, at, count)).await else {
                    return Ok(self.cached_diff(ask, base));
                };
                let next = next?;
                if next.base_commit != page.base_commit {
                    return Ok(WorkspaceDiffRead::BaseChanged);
                }
                files = next.files;
                left = next.left_out;
            }
            page.files = selected.entries(&PatchRead::TooLarge);
        }
        if !super::patches::load(ready, &mut page, until).await? {
            return Ok(WorkspaceDiffRead::BaseChanged);
        }
        Ok(answer(ask, base, None, Some(page)))
    }

    fn cached_diff(&self, ask: &ReadWorkspaceDiff, base: String) -> WorkspaceDiffRead {
        let machine = if self.is_disconnected(&ask.workspace) { Machine::NotConnected } else { Machine::Starting };
        let Some((observed, summary)) = self.observations.timed_value::<WorkspaceChanges>(&ask.workspace) else {
            return answer(ask, base, Some(machine), None);
        };
        if changed_base(ask, &summary.base_commit) {
            return WorkspaceDiffRead::BaseChanged;
        }
        let mut page = page_info(&summary, observed);
        if ask.paths.is_empty() {
            let tail = if let Some((at, count)) = ask.listed_at() {
                ChangedFilesPage::after_occurrence(summary.base_commit, summary.files, &at, count, usize::MAX).files
            } else {
                summary.files
            };
            if tail.is_empty() && summary.left_out != 0 {
                return answer(ask, base, Some(machine), None);
            }
            page.files = tail.into_iter().map(|file| entry(file, None, PatchRead::OutOfTime)).collect();
            page.remaining = summary.left_out;
        } else if summary.left_out == 0 {
            let mut selected = Selection::new(ask);
            for file in summary.files {
                selected.add(file);
            }
            page.files = selected.entries(&PatchRead::OutOfTime);
        } else {
            return answer(ask, base, Some(machine), None);
        }
        answer(ask, base, Some(machine), Some(page))
    }
}

/// Skip running git for patches when even the names alone cannot fit.
fn minimum_size(files: &[FileRead]) -> usize {
    files.iter().map(|e| e.file.path.len() + r#"{"path":"","change":""}"#.len()).sum()
}

fn changed_base(ask: &ReadWorkspaceDiff, commit: &CommitId) -> bool {
    ask.after.as_ref().is_some_and(|a| a.base_commit != *commit)
}

fn page_info(summary: &ChangeSummary, observed_at_ms: i64) -> DiffPage {
    DiffPage {
        observed_at_ms,
        base_commit: summary.base_commit.clone(),
        total_files: summary.left_out.saturating_add(u64::try_from(summary.files.len()).unwrap_or(u64::MAX)),
        lines: summary.lines,
        files: Vec::new(),
        remaining: 0,
    }
}

fn answer(
    ask: &ReadWorkspaceDiff,
    base: String,
    machine: Option<Machine>,
    page: Option<DiffPage>,
) -> WorkspaceDiffRead {
    WorkspaceDiffRead::Read { diff: Box::new(DiffRead { workspace: ask.workspace.clone(), base, machine, page }) }
}

async fn more(ready: &ReadyWorktree, after: ChangedFileAt, occurrence: usize) -> Result<ChangedFilesPage, ApiError> {
    let page = ListChangedFiles { path: ready.path().to_owned(), base_ref: ready.workspace().base_ref.clone(), after };
    if page.after.path.contains(char::REPLACEMENT_CHARACTER) {
        ready.link().call(ListChangedFilesAt { page, occurrence }).await
    } else {
        ready.link().call(page).await
    }
}

fn entry(file: ChangedFile, selected: Option<usize>, omitted: PatchRead) -> FileRead {
    let patch = if file.name_not_utf8 { PatchRead::InvalidPathEncoding } else { omitted };
    FileRead { file, patch, selected }
}

/// Index only requested paths as the worker returns pages. A rename can be requested by either name.
struct Selection<'a> {
    ask: &'a ReadWorkspaceDiff,
    groups: HashMap<&'a str, Vec<ChangedFile>>,
}

impl<'a> Selection<'a> {
    fn new(ask: &'a ReadWorkspaceDiff) -> Self {
        let groups = ask.paths.iter().skip(ask.paths_read()).map(|path| (path.as_str(), Vec::new())).collect();
        Self { ask, groups }
    }

    fn add(&mut self, file: ChangedFile) {
        if let Some(from) = file.from.as_deref()
            && from != file.path
            && let Some(group) = self.groups.get_mut(from)
        {
            group.push(file.clone());
        }
        if let Some(group) = self.groups.get_mut(file.path.as_str()) {
            group.push(file);
        }
    }

    fn entries(&self, omitted: &PatchRead) -> Vec<FileRead> {
        let mut entries = Vec::new();
        for (i, path) in self.ask.paths.iter().enumerate().skip(self.ask.paths_read()) {
            let selected = Some(i + 1);
            let group = &self.groups[path.as_str()];
            if group.is_empty() {
                let file = ChangedFile {
                    path: path.clone(),
                    status: ChangeStatus::Unknown,
                    from: None,
                    version: None,
                    lines: None,
                    name_not_utf8: false,
                };
                entries.push(FileRead { file, patch: PatchRead::Unchanged, selected });
            } else {
                entries.extend(group.iter().cloned().map(|file| entry(file, selected, omitted.clone())));
            }
        }
        entries
    }
}
