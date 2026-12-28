use std::future::{Future, ready};

use protocol::client::ApiError;
use protocol::model::SetupAttempt;
use protocol::worker::archiving::{ArchiveProgress, ArchiveReached, ArchiveStep, Archiving};
use protocol::worker::base_images::BaseImages;
use protocol::worker::repo_url::Repositories;
use protocol::worker::setup::WorkspaceSetup;
use protocol::worker::workspaces::Workspaces;
use protocol::worker::{
    ArchiveScript, ArchivedGit, BaseImagePrepared, CaptureArchive, CloneRepository, ImageScriptEnded, InitRepository,
    InspectRepository, LinkRepository, NamesGitHas, NamesGitHasReply, PrepareBaseImage, PrepareWorkspace, ReadRepoUrl,
    RemoveProjectClones, RemoveWorkspace, RepoUrlReply, RepositoryDetails, RestoreWorkspace, RunImageScript,
    SetupOutcome, SetupRefused, SetupState, SetupWorkspace, WorkspaceReady,
};
use rrpc::{Context, Feed, HandlerResult};

use super::worktree::Read;
use crate::calls::calls;
use crate::handle::WorkerState;
use crate::serve::Serves;

calls! {
    NamesGitHas => NamesGitHasReply,
    PrepareWorkspace => WorkspaceReady,
    CaptureArchive => ArchivedGit,
    RestoreWorkspace => (),
    RemoveWorkspace => (),
    ReadRepoUrl => RepoUrlReply,
    InspectRepository => RepositoryDetails,
    InitRepository => (),
    LinkRepository => (),
    CloneRepository => RepoUrlReply,
    RemoveProjectClones => (),
    PrepareBaseImage => BaseImagePrepared,
    RunImageScript => ImageScriptEnded,
    SetupWorkspace => SetupOutcome,
    ArchiveScript => Option<i32>,
}

impl Workspaces for Serves {
    async fn names(&self, cx: Context, request: NamesGitHas) -> HandlerResult<Result<NamesGitHasReply, ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(NamesGitHasReply { names: Vec::new() })).await)
    }

    async fn prepare(&self, cx: Context, request: PrepareWorkspace) -> HandlerResult<Result<WorkspaceReady, ApiError>> {
        let prepare = |worker: &mut WorkerState, prepare: PrepareWorkspace| {
            Ok(WorkspaceReady {
                path: format!("{}/{}", worker.workspace_root, prepare.workspace_name),
                branch: prepare.branch,
                base_ref: prepare.base_ref.unwrap_or_else(|| "origin/main".into()),
                warnings: Vec::new(),
                branches: None,
            })
        };
        cx.reply(self.worker.answer(request, prepare).await)
    }

    fn capture(&self, _: Context, request: CaptureArchive) -> impl Future<Output = Read<ArchivedGit>> {
        self.read(request, |worker, _| {
            let nothing = ArchivedGit { branches: Vec::new(), bundle: None, bundle_omitted: false };
            Ok(worker.archive_bundle.clone().unwrap_or(nothing))
        })
    }

    async fn restore(&self, cx: Context, request: RestoreWorkspace) -> HandlerResult<Result<(), ApiError>> {
        if let Some(held) = &request.archived
            && let Err(error) = self.fetch(held).await.map(|git| self.worker.state.lock().unpacked.push(git))
        {
            return cx.reply(Err(error));
        }
        cx.reply(self.worker.answer(request, |_, _| Ok(())).await)
    }

    async fn remove(&self, cx: Context, request: RemoveWorkspace) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(())).await)
    }
}

/// A script ends as soon as it starts unless a test answers its [`SetupWorkspace`].
impl WorkspaceSetup for Serves {
    fn status(&self, _: Context) -> impl Future<Output = rrpc::Result<Feed<SetupState, SetupState>>> {
        ready(Ok(self.worker.state.lock().setup.feed()))
    }

    fn start(
        &self,
        cx: Context,
        attempt: SetupAttempt,
        request: SetupWorkspace,
    ) -> impl Future<Output = HandlerResult<Result<(), SetupRefused>>> {
        ready(cx.reply(self.start_setup(attempt, request)))
    }

    fn cancel(&self, cx: Context, attempt: SetupAttempt) -> impl Future<Output = HandlerResult<()>> {
        self.end_setup(attempt, SetupOutcome::Stopped);
        ready(cx.reply(()))
    }

    fn log(&self, cx: Context) -> impl Future<Output = HandlerResult<String>> {
        ready(cx.reply(self.worker.state.lock().files.setup_log.clone()))
    }
}

impl Serves {
    fn start_setup(&self, attempt: SetupAttempt, request: SetupWorkspace) -> Result<(), SetupRefused> {
        {
            let state = self.worker.state.lock();
            match state.setup.get() {
                SetupState::Running(running) if running == attempt => return Ok(()),
                SetupState::Ended { attempt: ended, .. } if ended == attempt => return Ok(()),
                SetupState::Running(_) => return Err(SetupRefused::Busy),
                SetupState::Idle | SetupState::Ended { .. } => {}
            }
            state.setup.set(SetupState::Running(attempt));
        }
        let serves = self.clone();
        tokio::spawn(async move {
            let ended = serves.worker.answer(request, |_, _| Ok(SetupOutcome::Exited(0))).await;
            serves.end_setup(attempt, ended.unwrap_or_else(|error| SetupOutcome::Failed(error.message)));
        });
        Ok(())
    }

    fn end_setup(&self, attempt: SetupAttempt, outcome: SetupOutcome) {
        let state = self.worker.state.lock();
        if state.setup.get() == SetupState::Running(attempt) {
            state.setup.set(SetupState::Ended { attempt, outcome });
        }
    }
}

/// Nothing of the workspace runs, so it's drained as soon as it's asked, unless a test says otherwise.
impl Archiving for Serves {
    fn progress(
        &self,
        _: Context,
    ) -> impl Future<Output = rrpc::Result<Feed<Option<ArchiveProgress>, Option<ArchiveProgress>>>> {
        ready(Ok(self.worker.state.lock().archiving.feed()))
    }

    fn prepare(&self, cx: Context, attempt: u64, step: ArchiveStep) -> impl Future<Output = HandlerResult<()>> {
        let reached = |reached| ArchiveProgress { attempt, reached };
        let worker = self.worker.clone();
        match step {
            ArchiveStep::Close => worker.state.lock().archiving.set(Some(reached(ArchiveReached::Closed))),
            ArchiveStep::Drain => {
                let state = worker.state.lock();
                let drained = state.undrained.clone().map_or(ArchiveReached::Drained, ArchiveReached::DrainFailed);
                state.archiving.set(Some(reached(drained)));
            }
            ArchiveStep::Script(script) => {
                worker.state.lock().archiving.set(Some(reached(ArchiveReached::ScriptRunning)));
                tokio::spawn(async move {
                    let (code, error) = match worker.answer(*script, |_, _| Ok(Some(0))).await {
                        Ok(code) => (code, None),
                        Err(error) => (None, Some(error.message)),
                    };
                    let ended = ArchiveProgress { attempt, reached: ArchiveReached::ScriptEnded { code, error } };
                    worker.state.lock().archiving.set(Some(ended));
                });
            }
        }
        ready(cx.reply(()))
    }
}

impl Repositories for Serves {
    async fn read_url(&self, cx: Context, request: ReadRepoUrl) -> HandlerResult<Result<RepoUrlReply, ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(RepoUrlReply { url: None })).await)
    }

    async fn inspect(
        &self,
        cx: Context,
        request: InspectRepository,
    ) -> HandlerResult<Result<RepositoryDetails, ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(RepositoryDetails { url: None, empty: false })).await)
    }

    async fn init(&self, cx: Context, request: InitRepository) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(())).await)
    }

    async fn link(&self, cx: Context, request: LinkRepository) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(())).await)
    }

    async fn clone_to(&self, cx: Context, request: CloneRepository) -> HandlerResult<Result<RepoUrlReply, ApiError>> {
        cx.reply(self.worker.answer(request, |_, asked| Ok(RepoUrlReply { url: Some(asked.url) })).await)
    }

    async fn remove_clones(&self, cx: Context, request: RemoveProjectClones) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(())).await)
    }
}

impl BaseImages for Serves {
    async fn prepare(
        &self,
        cx: Context,
        request: PrepareBaseImage,
    ) -> HandlerResult<Result<BaseImagePrepared, ApiError>> {
        let prepared = || BaseImagePrepared { commit: "0000000".into(), warnings: Vec::new() };
        cx.reply(self.worker.answer(request, |_, _| Ok(prepared())).await)
    }

    async fn run_script(
        &self,
        cx: Context,
        request: RunImageScript,
    ) -> HandlerResult<Result<ImageScriptEnded, ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(ImageScriptEnded { code: Some(0) })).await)
    }
}
