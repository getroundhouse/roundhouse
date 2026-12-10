use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use protocol::attachment::AttachmentBytes;
use protocol::client::log::ReadLimit;
use protocol::client::subscriptions::Follow;
use protocol::client::tool_server_saves::SaveWhen;
use protocol::client::{
    ApiError, CLIENT_PROTOCOL_VERSION, ClientFrame, ClientRequest, ClientResponse, ErrorCode, HelloReply, HubFrame,
    ReplyOutcome, admin, attachments, comments, drafts, files, github_accounts, log, proposals, records, references,
    sessions, workspaces,
};
use protocol::event::SessionEvent;
use protocol::find::{Found, Needle};
use protocol::frame;
use protocol::model::{ClientDevice, CompactionLine, GitStatus, GithubSignIn, Place, Seq, Session};

use super::base_pages::{opened, paged};
use super::following::not_found;
use super::github;
use super::logs::{prompt_lines, read};
use super::parts::{part, worktree_video};
use super::stand_in::{claude, fixed_pairing, status, version};
use super::worker_reads::WorkerReads;
use super::world::{NOW_MS, ToolServerSaveWorld, World};

/// Nothing comes after a subscription's first frames, since nothing here changes.
pub(super) fn serve_connection(world: &World, stream: &Arc<UnixStream>) {
    let connection = NEXT_CONNECTION.fetch_add(1, Ordering::Relaxed);
    serve_requests(world, connection, stream);
    world.following.ended(connection);
}

static NEXT_CONNECTION: AtomicU64 = AtomicU64::new(0);

fn serve_requests(world: &World, connection: u64, stream: &Arc<UnixStream>) {
    let writer = Arc::new(Mutex::new(stream.clone()));
    world.following.connected(connection, writer.clone());
    let mut device: Option<ClientDevice> = None;
    for line in BufReader::new(stream.as_ref()).split(b'\n') {
        let Ok(line) = line else { return };
        let Ok(ClientFrame { id, request }) = frame::decode::<ClientFrame>(&line) else { return };
        world.asked.heard(&request);
        if let ClientRequest::Hello(hello) = &request {
            device.clone_from(&hello.device);
        }
        let lists_the_hub = follows_the_hub(&request);
        let reads_a_file = matches!(
            request,
            ClientRequest::AttachmentRead(_)
                | ClientRequest::NewWorkspaceDraftFileRead(_)
                | ClientRequest::WorkspaceFileRead(_)
        );
        if reads_a_file && world.hangs_up_reading.now() {
            world.held_list.hold();
            return;
        }
        let (first, outcome, then) = match answer(world, connection, device.as_ref(), request) {
            Ok(Outcome::Reply { first, response, then }) => (first, ReplyOutcome::Response(response), then),
            Ok(Outcome::Never) => continue,
            Err(error) => (Vec::new(), ReplyOutcome::Error(error), Vec::new()),
        };
        if world.held_replies.holds_back() {
            world.held_replies.wait();
        }
        let (now, later) =
            if lists_the_hub && world.held_list.holds_back() { (Vec::new(), then) } else { (then, Vec::new()) };
        if !write(&writer, first.into_iter().chain(std::iter::once(HubFrame::Reply { id, outcome })).chain(now)) {
            return;
        }
        if !later.is_empty() {
            let (writer, held) = (writer.clone(), world.held_list.clone());
            std::thread::spawn(move || {
                held.wait();
                write(&writer, later);
            });
        }
    }
}

fn follows_the_hub(request: &ClientRequest) -> bool {
    let ClientRequest::Subscribe(subscribe) = request else { return false };
    subscribe.start.iter().any(|start| start.follow == Follow::Hub)
}

/// `false` once the client has gone.
pub(super) fn write(writer: &Mutex<Arc<UnixStream>>, frames: impl IntoIterator<Item = HubFrame>) -> bool {
    let writer = writer.lock();
    let mut socket = writer.as_ref();
    frames.into_iter().all(|frame| socket.write_all(&frame::encode(&frame).unwrap()).is_ok())
}

pub(super) type Answer = Result<Outcome, ApiError>;

fn reads_of(world: &World, id: &protocol::model::WorkspaceId) -> Result<WorkerReads, ApiError> {
    if !world.has_workspace(id) {
        return Err(not_found("workspace"));
    }
    Ok(world.worker_reads.get(id).cloned().unwrap_or_default())
}

impl Outcome {
    pub(super) fn reply(response: ClientResponse) -> Self {
        Outcome::Reply { first: Vec::new(), response, then: Vec::new() }
    }
}

#[expect(clippy::large_enum_variant, reason = "one is made for each request and sent straight away, never kept")]
pub(super) enum Outcome {
    /// `first` goes before the reply, as a workspace's list before the reply to `Subscribe`.
    Reply { first: Vec<HubFrame>, response: ClientResponse, then: Vec<HubFrame> },
    /// Leaves the app waiting, as for a screen that shows something under way.
    Never,
}

#[expect(clippy::too_many_lines, reason = "a flat dispatch, with one short arm per request")]
fn answer(world: &World, connection: u64, device: Option<&ClientDevice>, request: ClientRequest) -> Answer {
    use ClientRequest as R;
    use ClientResponse as C;

    use super::submissions as sub;
    let reply = |response| Ok(Outcome::reply(response));
    match request {
        R::Hello(_) => reply(C::Hello(HelloReply {
            protocol_version: CLIENT_PROTOCOL_VERSION,
            hub_version: version(world).to_string(),
        })),
        R::HubStatus => reply(C::HubStatus(status(world))),
        R::Subscribe(subscribe) => Ok(super::following::subscribe(world, connection, subscribe)),
        R::RepoList => reply(C::Repos(records::Repos { repos: world.repos_listed() })),
        R::GithubRepositoryList(asked) => github::repositories_seen(world, &asked),
        R::RepoAddLinked(_) => github::add_linked(world),
        R::ModelsFor(asked) => reply(C::ModelList(world.model_list_for(&asked)?)),
        // The app's own hub's agent, even for an older hub, so a screen of one draws it the same.
        R::AgentList => {
            reply(C::Agents(admin::Agents { agents: world.agents.clone().unwrap_or_else(|| vec![claude()]) }))
        }
        R::WorkspaceList(workspaces::WorkspaceList { include_archived }) => {
            reply(C::Workspaces(workspaces::Workspaces { workspaces: world.workspaces_listed(include_archived) }))
        }
        R::WorkspaceStatus(_) => reply(C::GitStatus(GitStatus::default())),
        R::WorkspaceDiff(workspaces::WorkspaceDiff { id }) => reply(C::GitDiff(world.whole_diff(&id))),
        R::WorkspaceSetupLog(workspaces::WorkspaceSetupLog { id }) => {
            reply(C::SetupLog(workspaces::SetupLog { text: world.setup_logs.get(&id).cloned().unwrap_or_default() }))
        }
        R::WorkspacePullRequest(workspaces::WorkspacePullRequest { id }) => {
            reply(C::PullRequest(workspaces::PullRequestReply {
                pull_request: world.github_says.pull_requests.get(&id).cloned(),
            }))
        }
        R::ReferencesRead(references::ReferencesRead { references, .. }) => {
            let references = references.iter().map(|ask| github::reference(world, ask)).collect();
            reply(C::References(references::References { references }))
        }
        R::CommentList(comments::CommentList { workspace_id }) => {
            reply(C::Comments(comments::Comments { comments: world.comments_listed(&workspace_id) }))
        }
        R::SessionList(sessions::SessionList { workspace_id }) => {
            reply(C::Sessions(sessions::Sessions { sessions: world.sessions_listed(&workspace_id) }))
        }
        // A draft is kept only when submissions are accepted; otherwise it is taken without changing records.
        R::SessionGet(sessions::SessionGet { id }) => reply(C::Session(world.session(&id)?)),
        R::SessionDraft(asked) => sub::session_draft(world, asked),
        R::SessionDecisionDraft(asked) => sub::session_decision_draft(world, asked),
        // Answers as a hub that started it would, though it keeps no record of it.
        R::GithubSignInStart(github_accounts::GithubSignInStart { id }) => {
            let status = world.sign_in_answer.clone().ok_or_else(|| read_only("change anything"))?;
            reply(C::GithubSignIn(GithubSignIn { id, status, rev: world.after_listed() }))
        }
        R::WorkspaceFileDiff(workspaces::WorkspaceFileDiff { id, path, untracked, first_line, .. }) => {
            // From the whole diff, where the world gives no worker reads.
            if !world.worker_reads.contains_key(&id)
                && let Some(diff) = world.file_diff_of_diff(&id, &path)
            {
                return reply(C::FileDiff(diff));
            }
            let at = protocol::model::ChangedFileAt { untracked, path };
            reply(C::FileDiff(reads_of(world, &id)?.file_diff(at, first_line)?))
        }
        // The dialog's files are among the world's attachments.
        R::NewWorkspaceDraftFileRead(drafts::NewWorkspaceDraftFileRead { id }) => {
            let data = world.attachments.get(&id).ok_or_else(|| not_found("file"))?;
            reply(C::AttachmentData(attachments::AttachmentData { data: AttachmentBytes::new(data.clone()) }))
        }
        R::SessionEnsure(sessions::SessionEnsure { workspace_id, .. }) => {
            let open = world.sessions_listed(&workspace_id).into_iter().rfind(Session::is_open);
            reply(C::Session(open.ok_or_else(|| read_only("give this workspace a chat"))?))
        }
        R::SessionRead(log::SessionRead { id, from_seq, limit, max_bytes, .. }) => {
            let session = world.session(&id)?;
            let events = read(ReadLimit::asked(limit, max_bytes), world.events_from(&id, from_seq));
            reply(C::Events(log::Events { events, last_seq: session.last_seq }))
        }
        R::SessionPromptList(log::SessionPromptList { id }) => {
            world.session(&id)?;
            reply(C::Prompts(log::Prompts { prompts: prompt_lines(world, &id) }))
        }
        R::SessionCompactionList(log::SessionCompactionList { id }) => {
            world.session(&id)?;
            let compactions = world.events_from(&id, Seq::new(1)).filter_map(CompactionLine::of);
            reply(C::Compactions(log::Compactions { compactions: compactions.collect() }))
        }
        R::SessionFind(log::SessionFind { id, subagent, query }) => {
            world.session(&id)?;
            let needle = Needle::new(&query).map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))?;
            let subagent = world.subagent_named(&id, subagent.as_ref());
            let theirs: Vec<&SessionEvent> = world.placed_from(&id, subagent.as_ref(), Place::new(1)).collect();
            let places = theirs.iter().filter(|event| needle.is_in_event(&event.body)).map(|event| event.place);
            let through = theirs.last().map_or(Place::new(0), |event| event.place);
            reply(C::Found(Found { places: places.collect(), through }))
        }
        R::SessionReadPlaces(log::SessionReadPlaces { id, subagent, from_place, limit, max_bytes, .. }) => {
            world.session(&id)?;
            let subagent = world.subagent_named(&id, subagent.as_ref());
            let last_place =
                world.placed_from(&id, subagent.as_ref(), Place::new(1)).last().map_or(Place::new(0), |e| e.place);
            let events =
                read(ReadLimit::asked(limit, max_bytes), world.placed_from(&id, subagent.as_ref(), from_place));
            reply(C::PlacedEvents(log::PlacedEvents { events, last_place }))
        }
        // The world keeps only each proposal's newest revision, so it reads no earlier one.
        R::ProposalRevisionsRead(proposals::ProposalRevisionsRead { id, from, .. }) => {
            let proposal = world.proposals.values().flatten().find(|proposal| proposal.id == id);
            let current = &proposal.ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no such proposal"))?.current;
            let revisions = match from.cmp(&current.number) {
                std::cmp::Ordering::Less => {
                    return Err(ApiError::new(ErrorCode::Unsupported, "the fake hub keeps only the newest revision"));
                }
                std::cmp::Ordering::Equal => vec![current.clone()],
                std::cmp::Ordering::Greater => Vec::new(),
            };
            reply(C::ProposalRevisions(proposals::ProposalRevisions { revisions, newest: current.number }))
        }
        R::AttachmentRead(attachments::AttachmentRead { id, .. }) => {
            let data = world.attachments.get(&id).ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no such file"))?;
            reply(C::AttachmentData(attachments::AttachmentData { data: AttachmentBytes::new(data.clone()) }))
        }
        R::AttachmentReadRange(attachments::AttachmentReadRange { id, start, length, .. }) => {
            reply(C::FileRange(part(world.attachments.get(&id), start, length)?))
        }
        R::WorkspaceFiles(_) => reply(C::WorktreeFiles(world.worktree.clone())),
        R::WorkspaceFolderRead(files::WorkspaceFolderRead { path, .. }) => {
            let files = world
                .worktree_folders
                .get(&path)
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no such folder"))?;
            reply(C::WorktreeFiles(files.clone()))
        }
        R::WorkspaceFileRead(files::WorkspaceFileRead { path, .. }) => {
            if let Some(text) = world.worktree_texts.read(&path)? {
                return reply(C::FileContents(text));
            }
            let file =
                world.worktree_files.get(&path).ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no such file"))?;
            reply(C::FileContents(world.worktree_texts.read_from_world(file.clone())))
        }
        R::WorkspaceFilePatch(files::WorkspaceFilePatch { path, patch, made_from, .. }) => {
            reply(C::FilePatched(world.worktree_texts.patch(&path, &patch, &made_from)?))
        }
        R::WorkspaceFileReadAt(files::WorkspaceFileReadAt { path, .. }) => {
            let file =
                world.base_files.get(&path).ok_or_else(|| ApiError::new(ErrorCode::NotFound, "not in the base"))?;
            reply(C::FileContents(file.clone()))
        }
        R::WorkspaceFileOpenAt(files::WorkspaceFileOpenAt { path, .. }) => reply(C::FileOpened(opened(world, &path)?)),
        R::WorkspaceFilePages(files::WorkspaceFilePages { path, page_lines, pages, .. }) => {
            reply(C::FilePages(paged(world, &path, page_lines, &pages)?))
        }
        R::WorkspaceFileReadRange(files::WorkspaceFileReadRange { path, start, length, .. }) => {
            reply(C::FileRange(part(worktree_video(world, &path), start, length)?))
        }
        R::CommentAdd(asked) => sub::comment_add(world, asked),
        R::SessionCreate(asked) => sub::session_create(world, asked),
        R::SessionPrompt(_) => sub::prompt_recorded(world),
        R::SessionSend(_) => sub::prompt_sent(world),
        R::ProposalAnswer(asked) => sub::proposal_answer(world, asked),
        R::SessionQueue(asked) => sub::session_queue(world, asked),
        R::SessionConversationStart(asked) => sub::conversation_start(world, device, &asked),
        R::SessionConversationEnd(asked) => sub::conversation_end(world, &asked),
        R::NewWorkspaceDraftKeep(asked) => sub::new_workspace_draft_keep(world, asked),
        R::SessionDecide(_) | R::SessionReplyHeard(_) | R::SessionSpeaking(_) => sub::ok(world),
        R::HubShutdown
        | R::HubRestart
        | R::HubUpdateTo(_)
        | R::HubShutdownIfIdle
        | R::HubConfigure(_)
        | R::RepoAdd(_)
        | R::WorkspaceArchive(_)
        | R::WorkspaceRestore(_)
        | R::WorkspaceRename(_)
        | R::WorkspaceRerunSetup(_)
        | R::CommentEdit(_)
        | R::CommentDelete(_)
        | R::ProposalAnotherRound(_)
        | R::AttachmentAdd(_)
        | R::AttachmentRemove(_)
        | R::SessionChangeQueued(_)
        | R::SessionUnqueue(_)
        | R::SessionSendQueued(_)
        | R::SessionCancel(_)
        | R::SessionCompact(_)
        | R::SessionConfigure(_)
        | R::SessionClose(_)
        | R::SessionReopen(_)
        | R::SessionCallOffWait(_)
        | R::SessionMarkRead(_)
        | R::SessionMarkUnread(_)
        | R::SessionRename(_)
        | R::AccountConnect(_)
        | R::AccountSetDefault(_)
        | R::AccountSetAutomatic(_)
        | R::SessionAssignAccount(_)
        | R::AccountDisconnect(_)
        | R::AccountSetReserve(_)
        | R::GithubAccountConnect(_)
        | R::GithubAccountDisconnect(_)
        | R::GithubAccountSetDefault(_)
        | R::GithubSignInCancel(_)
        | R::GithubAppMake(_)
        | R::GithubAppRemove(_)
        | R::ToolServerAdd(_)
        | R::ToolServerEdit(_)
        | R::ToolServerRemove(_)
        | R::ToolSignInFinish(_)
        | R::ToolSignInCancel(_)
        | R::NewWorkspaceDraftFileAdd(_)
        | R::NewWorkspaceDraftFileRemove(_) => Err(read_only("change anything")),
        R::SessionRestartAgent(restart) => super::restarts::restart_agent(world, &restart),
        R::SessionReloadToolServer(_) => world.tool_server_reload_refused.clone().map_or_else(|| reply(C::Ok), Err),
        R::ToolServerSave(save) => match world.tool_server_save.clone() {
            ToolServerSaveWorld::Asking => Ok(Outcome::Never),
            ToolServerSaveWorld::Refused => Err(read_only("change anything")),
            ToolServerSaveWorld::Answers(_) if save.when != SaveWhen::Listed => Err(read_only("change anything")),
            ToolServerSaveWorld::Answers(answer) => reply(C::ToolServerSaved(answer?)),
        },
        R::ToolServerSaveCancel(_) => reply(C::Ok),
        R::ToolSignInStart(_) => {
            let answer = world.tool_sign_in_answer.clone();
            reply(C::ToolSignInBegun(answer.unwrap_or_else(|| Err(read_only("change anything")))?))
        }
        R::GithubAccountConnectGh => github::connect_gh(world),
        R::HubGhLogin => github::gh_login(world),
        R::HubMachineLogins => github::machine_logins(world),
        R::GithubAppInstallationsConnect(_) => github::look_for_installations(world),
        R::GithubAppManifestWrite(write) => reply(github::manifest(write)),
        R::NewWorkspaceCreate(asked) => sub::new_workspace_create(world, asked),
        R::WorkspaceCommentDraft(asked) => sub::workspace_comment_draft(world, asked),
        // Left unanswered, so a screen can show the app waiting on them. A record saying a workspace is being made is
        // the world's to give.
        R::WorkspaceCreate(_) | R::WorkspaceRegenerateTitle(_) => Ok(Outcome::Never),
        R::PairingStart if world.pairing.is_some() => reply(C::Pairing(fixed_pairing())),
        R::PairingWait(_) if world.pairing.is_some() => match world.pairing.and_then(|p| p.paired_device) {
            Some(name) => reply(C::Device(protocol::pairing::Device {
                id: "dev-1".into(),
                name: name.to_string(),
                paired_at_ms: NOW_MS,
                last_seen_ms: NOW_MS,
                connections: 1,
            })),
            None => Ok(Outcome::Never),
        },
        R::PairingStart
        | R::PairingWait(_)
        | R::DeviceList
        | R::DeviceRevoke(_)
        | R::ToolServerCheck(_)
        | R::Unknown => Err(ApiError::new(ErrorCode::Unsupported, "a fake hub doesn't know that request")),
        R::TerminalRows(rows) => super::terminals::rows(world, &rows),
        R::TerminalBounds(bounds) => super::terminals::bounds(world, &bounds),
        R::TerminalText(text) => super::terminals::text(world, &text),
        R::TerminalOpen(_) | R::TerminalTyped(_) | R::TerminalFit(_) | R::TerminalClose(_) => {
            Err(read_only("change a terminal"))
        }
    }
}

pub(super) fn read_only(what: &str) -> ApiError {
    ApiError::new(ErrorCode::Unsupported, format!("a fake hub holds only what it was made with, so it can't {what}"))
}
