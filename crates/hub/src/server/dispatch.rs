use std::sync::Arc;

use protocol::client::{
    ApiError, ClientRequest, ErrorCode, Incoming, accounts, admin, agent, attachments, comments, conversation, drafts,
    files, github_accounts, github_apps, log, new_workspace, queue, records, references, sessions, tool_server_saves,
    tool_servers, tool_sign_ins, waits, workspaces,
};
use protocol::model::ByteRange;

use super::Connection;
use super::hello::Greeting;
use crate::attachment_files::FileFor;
use crate::hub::Hub;
use crate::session::{ReadingOn, Unready};
use crate::store::AddedBy;

pub(super) async fn handle<T: protocol::client::Respond>(
    hub: &Arc<Hub>,
    connection: &Arc<Connection>,
    greeting: Greeting,
    request: ClientRequest,
) -> Result<T, ApiError> {
    // Both forms of rename check receipts under the writer with the connection's authenticated key.
    if matches!(request, ClientRequest::ProjectRename(_)) {
        return perform(hub, connection, greeting, request).await;
    }
    let caller = Some(greeting.device.id.as_str());
    let policy = crate::retries::policy(request.durable_method(), greeting.operation_id.as_ref(), request.retry())?;
    let Some(attempt) = hub.client_attempts.enter(caller, policy, greeting.operation_id.is_some(), &request)? else {
        return perform(hub, connection, greeting, request).await;
    };
    let reply = request.replier::<T>();
    let operation = greeting.operation_id.as_ref().and_then(|_| attempt.operation());
    let result = attempt
        .run(async || {
            let Some(operation) = operation else { return perform(hub, connection, greeting, request).await };
            if let Some(saved) = hub.recorded(operation).await? {
                return super::replay::replay(hub, saved, &request).await;
            }
            operation.run(perform(hub, connection, greeting, request)).await
        })
        .await?;
    reply(result).ok_or_else(|| crate::error::internal("the shared reply was for another request"))
}

#[expect(clippy::too_many_lines, reason = "a flat dispatch, with one short arm per request")]
async fn perform<T: protocol::client::Respond>(
    hub: &Arc<Hub>,
    connection: &Arc<Connection>,
    greeting: Greeting,
    request: ClientRequest,
) -> Result<T, ApiError> {
    use Incoming as R;
    let Greeting { device, .. } = greeting;
    Ok(match request.dispatch::<T>() {
        R::Hello(_, _) => return Err(ApiError::new(ErrorCode::InvalidRequest, "already said hello")),
        R::Unknown => return Err(hub.unsupported(None)),
        R::TerminalOpen(open, reply) => reply(hub.terminal_open(open).await?),
        R::TerminalRows(rows, reply) => reply(hub.terminal_rows(rows).await?),
        R::TerminalBounds(asked, reply) => reply(hub.terminal_bounds(asked).await?),
        R::TerminalText(asked, reply) => reply(hub.terminal_text(asked).await?),
        R::TerminalTyped(typed, reply) => reply(hub.terminal_typed(typed).await?.await?),
        R::TerminalFit(fit, reply) => reply(hub.terminal_fit(fit).await?.await?),
        R::TerminalClose(close, reply) => reply(hub.terminal_close(close).await?),
        R::Subscribe(asked, reply) => reply(super::subscribe::subscribe(hub, connection, asked).await),

        // Goes at client protocol 8. Clients on 6 need the code separately to wait.
        R::PairingStart(reply) => {
            let invitation = hub.pairing_start(&connection.access).await?;
            reply(protocol::pairing::Pairing {
                code: invitation.link.code.clone(),
                link: invitation.link,
                expires_at_ms: invitation.expires_at_ms,
            })
        }
        R::PairingWait(protocol::client::devices::PairingWait { code }, reply) => {
            let mut closed = connection.closed.subscribe();
            tokio::select! {
                result = hub.pairing_wait(code) => reply(result?),
                _ = closed.wait_for(|closed| *closed) => return Err(ApiError::new(ErrorCode::Unavailable, "connection closed")),
            }
        }
        R::DeviceList(reply) => reply(protocol::client::devices::Devices { devices: hub.device_list().await? }),
        R::DeviceRevoke(protocol::client::devices::DeviceRevoke { id }, reply) => {
            hub.device_revoke(id).await?;
            reply(())
        }
        R::HubStatus(reply) => reply(hub.status()),
        R::HubShutdown(reply) => {
            hub.request_stop();
            reply(())
        }
        R::HubShutdownIfIdle(reply) => {
            hub.shutdown_if_idle()?;
            reply(())
        }
        R::HubRestart(reply) => {
            // Counted as it's read, so this request is among those under way until its reply has gone.
            hub.request_restart(1);
            reply(())
        }
        R::HubUpdateTo(admin::HubUpdateTo { version }, reply) => {
            hub.update_to(version).await?;
            reply(())
        }
        R::ClientInUse(admin::ClientInUse { in_use }, reply) => {
            connection.in_use.set(in_use);
            reply(())
        }
        R::HubConfigure(asked, reply) => reply(hub.configure(connection.access.clone(), asked.settings).await?),
        R::CheckProjectFolder(asked, reply) => reply(hub.check_project_folder(asked.path).await?),
        R::ChangeProject(asked, reply) => reply(hub.change_project(asked).await?),
        R::ChangeArchive(asked, reply) => reply(hub.change_archive(asked).await?),
        R::ProjectAdd(plan, reply) => reply(hub.add_project(plan).await?),
        R::ProjectProgress(asked, reply) => reply(hub.project_progress(&asked)),
        R::StartImageSetup(asked, reply) => reply(hub.start_image_setup(asked).await?),
        R::ChangeProvider(asked, reply) => reply(hub.change_provider(asked).await?),
        R::MachineInfo(_, reply) => reply(hub.machine_info().await?),
        R::ChooseLocalCli(asked, reply) => reply(hub.choose_local_cli(asked).await?),
        R::SaveWorkspaceScripts(asked, reply) => reply(hub.save_workspace_scripts(asked).await?),
        R::ChangeMachine(asked, reply) => reply(hub.change_machine(asked).await?),
        R::ReadBuildLog(asked, reply) => reply(protocol::client::machines::BuildLog {
            text: hub.blocking(move |store| store.image_log(&asked.project, &asked.image)).await?,
        }),
        R::ProjectRename(asked, reply) => {
            reply(hub.rename_for_record(&connection.access, greeting.operation_id.as_ref(), asked).await?)
        }
        R::RepoAdd(records::RepoAdd { path }, reply) => reply(hub.repo_add(path).await?),
        R::RepoAddLinked(records::RepoAddLinked { repository }, reply) => reply(hub.repo_add_linked(repository).await?),
        R::ListRepositoryOwners(asked, reply) => reply(if asked.include_github {
            hub.repository_owners().await?
        } else {
            protocol::client::github_repositories::RepositoryOwners { owners: vec![] }
        }),
        R::GithubRepositoryList(asked, reply) => reply(hub.github_repository_list(asked).await?),
        R::RepoList(reply) => reply(hub.project_list().await?),
        R::ModelsFor(asked, reply) => reply(hub.models_for(asked).await?),
        R::AgentList(reply) => reply(admin::Agents { agents: hub.agent_list() }),
        R::WorkspaceCreate(
            workspaces::WorkspaceCreate { project_id, repository_id, name, base_ref, client_request_id },
            reply,
        ) => reply(hub.make_workspace(project_id, repository_id, name, base_ref, client_request_id, None).await?),
        R::WorkspaceList(workspaces::WorkspaceList { include_archived }, reply) => {
            reply(workspaces::Workspaces { workspaces: hub.workspace_list(include_archived).await? })
        }
        R::WorkspaceArchive(workspaces::WorkspaceArchive { id, force }, reply) => {
            reply(hub.workspace_archive(id, force).await?)
        }
        R::WorkspaceRestore(workspaces::WorkspaceRestore { id }, reply) => reply(hub.workspace_restore(id).await?),
        R::WorkspaceRename(workspaces::WorkspaceRename { id, title }, reply) => {
            reply(hub.workspace_rename(id, &title).await?)
        }
        R::WorkspaceCommentDraft(drafts::WorkspaceCommentDraft { id, draft }, reply) => {
            reply(hub.workspace_comment_draft(id, draft).await?)
        }
        R::WorkspaceRegenerateTitle(workspaces::WorkspaceRegenerateTitle { id }, reply) => {
            reply(hub.workspace_regenerate_title(id).await?)
        }
        R::WorkspaceStatus(workspaces::WorkspaceStatus { id }, reply) => reply(hub.workspace_status(id).await?),
        R::WorkspaceDiff(workspaces::WorkspaceDiff { id }, reply) => reply(hub.workspace_diff(id).await?),
        R::WorkspaceFileDiff(asked, reply) => reply(hub.workspace_file_diff(asked).await?),
        R::WorkspaceFiles(files::WorkspaceFiles { id }, reply) => reply(hub.workspace_files(id).await?),
        R::WorkspaceFolderRead(files::WorkspaceFolderRead { id, path }, reply) => {
            reply(hub.workspace_folder_read(id, path).await?)
        }
        R::WorkspaceFileRead(files::WorkspaceFileRead { id, path }, reply) => {
            reply(hub.workspace_file_read(id, path).await?)
        }
        R::WorkspaceFileReadAt(files::WorkspaceFileReadAt { id, commit, path }, reply) => {
            reply(hub.workspace_file_read_at(id, commit, path).await?)
        }
        R::WorkspaceFileOpenAt(files::WorkspaceFileOpenAt { id, commit, path }, reply) => {
            reply(hub.workspace_file_open_at(id, commit, path).await?)
        }
        R::WorkspaceFilePages(asked, reply) => reply(hub.workspace_file_pages(asked).await?),
        R::WorkspaceFileReadRange(files::WorkspaceFileReadRange { id, path, start, length }, reply) => {
            reply(hub.workspace_file_read_range(id, path, ByteRange::new(start, length)?).await?)
        }
        R::WorkspaceFilePatch(asked, reply) => reply(hub.workspace_file_patch(asked).await?),
        R::WorkspaceSetupLog(workspaces::WorkspaceSetupLog { id }, reply) => {
            reply(workspaces::SetupLog { text: hub.workspace_setup_log(id).await? })
        }
        R::WorkspaceRerunSetup(workspaces::WorkspaceRerunSetup { id }, reply) => {
            reply(hub.workspace_rerun_setup(id).await?)
        }
        R::WorkspacePullRequest(workspaces::WorkspacePullRequest { id }, reply) => {
            reply(workspaces::PullRequestReply { pull_request: hub.workspace_pull_request(id).await? })
        }
        R::ReferencesRead(references::ReferencesRead { workspace, references }, reply) => {
            reply(references::References { references: hub.references_read(&workspace, references).await? })
        }
        R::CommentAdd(comments::CommentAdd { workspace_id, path, side, line, text, client_request_id }, reply) => {
            reply(hub.comment_add(workspace_id, path, side, line, text, client_request_id).await?)
        }
        R::CommentList(comments::CommentList { workspace_id }, reply) => {
            reply(comments::Comments { comments: hub.comment_list(workspace_id).await? })
        }
        R::CommentEdit(comments::CommentEdit { id, text }, reply) => reply(hub.comment_edit(id, text).await?),
        R::CommentDelete(comments::CommentDelete { id }, reply) => {
            hub.comment_delete(id).await?;
            reply(())
        }
        R::SessionCreate(sessions::SessionCreate { workspace_id, agent: kind, settings, client_request_id }, reply) => {
            reply(hub.session_create(workspace_id, kind, settings, client_request_id).await?)
        }
        R::SessionEnsure(sessions::SessionEnsure { workspace_id, agent: kind }, reply) => {
            reply(hub.session_ensure(workspace_id, kind).await?)
        }
        R::SessionList(sessions::SessionList { workspace_id }, reply) => {
            reply(sessions::Sessions { sessions: hub.session_list(workspace_id).await? })
        }
        R::SessionGet(sessions::SessionGet { id }, reply) => reply(hub.session_get(id).await?),
        R::SessionRead(log::SessionRead { id, from_seq, limit, max_bytes, include_raw }, reply) => {
            reply(hub.session_read(id, from_seq, limit, max_bytes, include_raw).await?)
        }
        R::SessionPromptList(log::SessionPromptList { id }, reply) => {
            reply(log::Prompts { prompts: hub.session_prompt_list(id).await? })
        }
        R::SessionCompactionList(log::SessionCompactionList { id }, reply) => {
            reply(log::Compactions { compactions: hub.session_compaction_list(id).await? })
        }
        R::TranscriptSearch(ask, reply) => reply(hub.transcript_search(ask).await?),
        R::TranscriptPreview(ask, reply) => reply(hub.transcript_preview(ask).await?),
        R::SessionFind(ask, reply) => reply(hub.session_find(ask.id, ask.subagent, &ask.query).await?),
        R::SessionReadPlaces(
            log::SessionReadPlaces { id, subagent, from_place, limit, max_bytes, include_raw },
            reply,
        ) => reply(hub.session_read_places(id, subagent, from_place, limit, max_bytes, include_raw).await?),
        R::ProposalAnswer(answer, reply) => reply(hub.answer_proposal(answer).await?),
        R::ProposalReply(answer, reply) => reply(hub.reply_to_proposal(answer).await?),
        R::ProposalAnotherRound(round, reply) => reply(hub.ask_another_round(round).await?),
        // Goes at client protocol 8. Clients on 6 ask for history by ID alone.
        R::ProposalRevisionsRead(read, reply) => reply(hub.proposal_revisions(read).await?),
        R::SessionPrompt(agent::SessionPrompt { id, client_msg_id, prompt }, reply) => {
            let (seq, duplicate) = hub.session_prompt(id, client_msg_id, prompt, Some(device)).await?;
            reply(agent::PromptRecorded { seq, duplicate })
        }
        R::SessionSend(agent::SessionSend { id, client_msg_id, prompt }, reply) => {
            reply(hub.session_send(id, Some(client_msg_id), prompt, Some(device), Unready::Queued).await?)
        }
        R::AttachmentAdd(attachments::AttachmentAdd { session_id, id, name, media_type, data }, reply) => {
            let kept_for = FileFor::Session(session_id);
            reply(hub.file_add(kept_for, id, name, media_type, data, AddedBy::Client).await?)
        }
        R::AttachmentRead(attachments::AttachmentRead { session_id, id }, reply) => {
            reply(attachments::AttachmentData { data: hub.file_read(FileFor::Session(session_id), id).await? })
        }
        R::AttachmentLocate(attachments::AttachmentLocate { session_id, id }, reply) => {
            reply(attachments::AttachmentLocation { path: hub.attachment_path(session_id, id).await? })
        }
        R::AttachmentReadRange(attachments::AttachmentReadRange { session_id, id, start, length }, reply) => {
            let range = ByteRange::new(start, length)?;
            reply(hub.file_read_range(FileFor::Session(session_id), id, range).await?)
        }
        R::AttachmentRemove(attachments::AttachmentRemove { session_id, id }, reply) => {
            hub.file_remove(FileFor::Session(session_id), id).await?;
            reply(())
        }
        R::NewWorkspaceDraftKeep(drafts::NewWorkspaceDraftKeep { draft }, reply) => {
            reply(hub.new_workspace_draft_keep(draft).await?)
        }
        R::NewWorkspaceDraftFileAdd(drafts::NewWorkspaceDraftFileAdd { id, name, media_type, data }, reply) => {
            reply(hub.file_add(FileFor::NewWorkspace, id, name, media_type, data, AddedBy::Client).await?)
        }
        R::NewWorkspaceDraftFileRead(drafts::NewWorkspaceDraftFileRead { id }, reply) => {
            reply(attachments::AttachmentData { data: hub.file_read(FileFor::NewWorkspace, id).await? })
        }
        R::NewWorkspaceDraftFileRemove(drafts::NewWorkspaceDraftFileRemove { id }, reply) => {
            hub.file_remove(FileFor::NewWorkspace, id).await?;
            reply(())
        }
        R::NewWorkspaceCreate(new_workspace::NewWorkspaceCreate { made_of, client_request_id }, reply) => {
            reply(hub.new_workspace_create(made_of, client_request_id).await?)
        }
        R::AccountSetDefault(asked, reply) => reply(hub.account_set_default(asked).await?),
        R::AccountSetAutomatic(asked, reply) => reply(hub.account_set_automatic(asked).await?),
        R::SessionAssignAccount(asked, reply) => reply(hub.session_assign_account(asked).await?),
        R::SessionRestartAgent(sessions::SessionRestartAgent { id, run, force }, reply) => {
            reply(hub.session_restart_agent(id, run, force).await?)
        }
        R::AccountSignInStart(asked, reply) => reply(hub.account_sign_in_start(asked).await?),
        R::AccountSignInFinish(asked, reply) => reply(hub.account_sign_in_finish(asked).await?),
        R::AccountSignInCancel(asked, reply) => {
            hub.account_sign_in_cancel(&asked.id);
            reply(())
        }
        R::AccountConnect(asked, reply) => reply(hub.account_connect(asked).await?),
        R::AccountDisconnect(accounts::AccountDisconnect { id }, reply) => reply(hub.account_disconnect(id).await?),
        R::AccountSetReserve(asked, reply) => reply(hub.account_set_reserve(asked).await?),
        R::GithubAccountConnect(asked, reply) => reply(hub.github_account_connect(asked).await?),
        R::GithubAccountConnectGh(reply) => reply(hub.github_account_connect_gh().await?),
        R::HubGhLogin(reply) => reply(hub.hub_gh_login().await?),
        R::HubMachineLogins(reply) => reply(hub.hub_machine_logins().await),
        R::GithubAccountDisconnect(github_accounts::GithubAccountDisconnect { id }, reply) => {
            reply(hub.github_account_disconnect(id).await?)
        }
        R::GithubLoginPreview(asked, reply) => reply(hub.github_login_preview(asked).await?),
        R::ProjectGithubSet(asked, reply) => reply(hub.project_github_set(asked).await?),
        R::GithubAccountSetDefault(asked, reply) => reply(hub.github_account_set_default(asked).await?),
        R::GithubSignInStart(asked, reply) => reply(hub.github_sign_in_start(asked).await?),
        R::GithubSignInCancel(github_accounts::GithubSignInCancel { id }, reply) => {
            reply(hub.github_sign_in_cancel(id).await?)
        }
        R::GithubAppManifestWrite(asked, reply) => reply(github::manifest(&asked)?),
        R::GithubAppMake(github_apps::GithubAppMake { code }, reply) => reply(hub.github_app_make(code).await?),
        R::GithubAppInstallationsConnect(github_apps::GithubAppInstallationsConnect { id }, reply) => {
            reply(hub.github_app_installations_connect(id).await?)
        }
        R::GithubAppRemove(github_apps::GithubAppRemove { id }, reply) => reply(hub.github_app_remove(id).await?),
        R::ToolServerCheck(asked, reply) => reply(hub.tool_server_check(asked).await?),
        // Begun as the connection reads it, by `in_order`, so a cancel it sends after finds it, and none comes here.
        // One that did is still saved and answered.
        R::ToolServerSave(asked, reply) => reply(hub.tool_server_save(asked, connection.closed.subscribe())?.await?),
        R::ToolServerSaveCancel(tool_server_saves::ToolServerSaveCancel { id }, reply) => {
            hub.tool_server_save_cancel(&id);
            reply(())
        }
        R::ToolServerAdd(..) => return Err(crate::tool_servers::needs_project()),
        R::ToolServerEdit(asked, reply) => reply(hub.tool_server_edit(asked).await?),
        R::ToolServerRemove(tool_servers::ToolServerRemove { id }, reply) => reply(hub.tool_server_remove(id).await?),
        R::ToolSignInStart(asked, reply) => reply(hub.tool_sign_in_start(asked).await?),
        R::ToolSignInFinish(asked, reply) => reply(hub.tool_sign_in_finish(asked).await?),
        R::ToolSignInCancel(tool_sign_ins::ToolSignInCancel { id }, reply) => {
            hub.tool_sign_in_cancel(&id);
            reply(())
        }
        R::SessionQueue(queue::SessionQueue { id, client_msg_id, prompt }, reply) => {
            reply(hub.session_queue(id, client_msg_id, prompt, Some(&device)).await?)
        }
        R::SessionChangeQueued(queue::SessionChangeQueued { id, client_msg_id, text }, reply) => {
            reply(hub.session_change_queued(id, client_msg_id, text).await?)
        }
        R::SessionUnqueue(queue::SessionUnqueue { id, client_msg_id }, reply) => {
            reply(hub.session_unqueue(id, client_msg_id).await?)
        }
        R::SessionSendQueued(queue::SessionSendQueued { id, client_msg_id }, reply) => {
            reply(hub.session_send_queued(id, client_msg_id).await?)
        }
        R::SessionDecide(agent::SessionDecide { id, approval_id, decision }, reply) => {
            hub.session_decide(id, approval_id, decision).await?;
            reply(())
        }
        R::SessionSwitchAgent(asked, reply) => reply(hub.live_session(&asked.id).await?.switch_agent(asked).await?),
        R::SessionConfigure(sessions::SessionConfigure { id, settings }, reply) => {
            reply(hub.session_configure(id, settings).await?)
        }
        R::SessionClose(sessions::SessionClose { id }, reply) => reply(hub.session_close(id).await?),
        R::SessionReopen(sessions::SessionReopen { id }, reply) => reply(hub.session_reopen(id).await?),
        R::SessionConversationStart(conversation::SessionConversationStart { id }, reply) => {
            reply(hub.session_conversation_start(id, device).await?)
        }
        R::SessionConversationEnd(conversation::SessionConversationEnd { id }, reply) => {
            reply(hub.session_conversation_end(id).await?)
        }
        R::SessionReplyHeard(conversation::SessionReplyHeard { id, message, ending }, reply) => {
            hub.session_reply_heard(id, Some(&device), message, ending).await?;
            reply(())
        }
        R::SessionSpeaking(conversation::SessionSpeaking { id, through }, reply) => {
            let on = ReadingOn { connection: connection.id, closed: connection.closed.subscribe() };
            hub.session_speaking(id, Some(&device), on, through).await?;
            reply(())
        }
        R::SessionMarkRead(sessions::SessionMarkRead { id, through_seq }, reply) => {
            reply(hub.session_mark_read(id, through_seq).await?)
        }
        R::SessionMarkUnread(sessions::SessionMarkUnread { id }, reply) => reply(hub.session_mark_unread(id).await?),
        R::SessionCallOffWait(waits::SessionCallOffWait { id, wait }, reply) => {
            reply(hub.session_call_off_wait(id, wait).await?)
        }
        R::SessionDraft(drafts::SessionDraft { id, draft, typed_at_ms }, reply) => {
            reply(hub.session_draft(id, draft, typed_at_ms).await?)
        }
        R::ChatQuestionDraft(draft, reply) => reply(hub.draft_question(draft).await?),
        R::ChatQuestionAnswer(change, reply) => {
            hub.answer_question(change, None).await?;
            reply(())
        }
        R::SessionDecisionDraft(drafts::SessionDecisionDraft { id, draft }, reply) => {
            reply(hub.session_decision_draft(id, draft).await?)
        }
        R::SessionRename(sessions::SessionRename { id, title }, reply) => reply(hub.session_rename(id, &title).await?),
        R::SessionCancel(agent::SessionCancel { id }, reply) => {
            hub.session_cancel(id).await?;
            reply(())
        }
        R::SessionCompact(agent::SessionCompact { id, client_msg_id, keeping }, reply) => {
            hub.session_compact(id, client_msg_id, keeping).await?;
            reply(())
        }
        R::SessionGoal(agent::SessionGoal { id, change }, reply) => {
            hub.session_goal(id, change).await?;
            reply(())
        }
        R::SessionReloadToolServer(agent::SessionReloadToolServer { id, server }, reply) => {
            hub.session_reload_tool_server(id, server).await?;
            reply(())
        }
    })
}
