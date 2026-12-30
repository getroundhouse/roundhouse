use std::sync::Arc;

use protocol::client::{
    ApiError, ClientRequest, ErrorCode, Incoming, accounts, admin, attachments, comments, drafts, files,
    github_accounts, github_apps, references, tool_server_saves, tool_servers, tool_sign_ins, workspaces,
};
use protocol::model::ByteRange;

use super::Connection;
use super::hello::Greeting;
use crate::attachment_files::FileFor;
use crate::hub::Hub;
use crate::store::AddedBy;

pub(super) async fn handle<T: protocol::client::Respond>(
    hub: &Arc<Hub>,
    connection: &Arc<Connection>,
    greeting: Greeting,
    request: ClientRequest,
) -> Result<T, ApiError> {
    let caller = Some(greeting.device.id.as_str());
    let policy = crate::retries::policy(request.durable_method(), greeting.operation_id.as_ref(), request.retry())?;
    let Some(attempt) = hub.client_attempts.enter(caller, policy, greeting.operation_id.is_some(), &request)? else {
        return perform(hub, connection, request).await;
    };
    let reply = request.replier::<T>();
    let operation = greeting.operation_id.as_ref().and_then(|_| attempt.operation());
    let result = attempt
        .run(async || {
            let Some(operation) = operation else { return perform(hub, connection, request).await };
            if let Some(saved) = hub.recorded(operation).await? {
                return super::replay::replay(hub, saved, &request).await;
            }
            operation.run(perform(hub, connection, request)).await
        })
        .await?;
    reply(result).ok_or_else(|| crate::error::internal("the shared reply was for another request"))
}

#[expect(clippy::too_many_lines, reason = "a flat dispatch, with one short arm per request")]
async fn perform<T: protocol::client::Respond>(
    hub: &Arc<Hub>,
    connection: &Arc<Connection>,
    request: ClientRequest,
) -> Result<T, ApiError> {
    use Incoming as R;
    Ok(match request.dispatch::<T>() {
        R::Hello(_, _) => return Err(ApiError::new(ErrorCode::InvalidRequest, "already said hello")),
        R::Unknown => return Err(hub.unsupported(None)),
        R::TerminalOpen(open, reply) => reply(hub.terminal_open(open).await?),
        R::TerminalTyped(typed, reply) => reply(hub.terminal_typed(typed)?.await?),
        R::TerminalFit(fit, reply) => reply(hub.terminal_fit(fit)?.await?),
        R::TerminalClose(close, reply) => reply(hub.terminal_close(close).await?),
        R::Subscribe(asked, reply) => reply(super::subscribe::subscribe(hub, connection, asked).await),

        R::HubStatus(reply) => reply(hub.status()),
        R::HubShutdown(reply) => {
            hub.request_stop();
            reply(())
        }
        R::ClientInUse(admin::ClientInUse { in_use }, reply) => {
            connection.in_use.set(in_use);
            reply(())
        }
        R::ChangeProject(asked, reply) => reply(hub.change_project(asked).await?),
        R::ChangeArchive(asked, reply) => reply(hub.change_archive(asked).await?),
        R::StartImageSetup(asked, reply) => reply(hub.start_image_setup(asked).await?),
        R::ChangeProvider(asked, reply) => reply(hub.change_provider(asked).await?),
        R::ChangeMachine(asked, reply) => reply(hub.change_machine(asked).await?),
        R::ReadBuildLog(asked, reply) => reply(protocol::client::machines::BuildLog {
            text: hub.blocking(move |store| store.image_log(&asked.project, &asked.image)).await?,
        }),
        R::AgentList(reply) => reply(admin::Agents { agents: hub.agent_list() }),
        R::WorkspaceCommentDraft(drafts::WorkspaceCommentDraft { id, draft }, reply) => {
            reply(hub.workspace_comment_draft(id, draft).await?)
        }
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
        R::ReferencesRead(references::ReferencesRead { workspace, references }, reply) => {
            reply(references::References { references: hub.references_read(&workspace, references).await? })
        }
        R::CommentAdd(asked, reply) => reply(hub.comment_add(asked).await?),
        R::CommentEdit(comments::CommentEdit { id, text }, reply) => reply(hub.comment_edit(id, text).await?),
        R::CommentDelete(comments::CommentDelete { id }, reply) => {
            hub.comment_delete(id).await?;
            reply(())
        }
        R::ProposalAnswer(answer, reply) => reply(hub.answer_proposal(answer).await?),
        R::ProposalReply(answer, reply) => reply(hub.reply_to_proposal(answer).await?),
        R::ProposalAnotherRound(round, reply) => reply(hub.ask_another_round(round).await?),
        R::AttachmentAdd(attachments::AttachmentAdd { chat_id, id, name, media_type, data }, reply) => {
            let kept_for = FileFor::Chat(chat_id);
            reply(hub.file_add(kept_for, id, name, media_type, data, AddedBy::Client).await?)
        }
        R::AttachmentRead(attachments::AttachmentRead { chat_id, id }, reply) => {
            reply(attachments::AttachmentData { data: hub.file_read(FileFor::Chat(chat_id), id).await? })
        }
        R::AttachmentReadRange(attachments::AttachmentReadRange { chat_id, id, start, length }, reply) => {
            let range = ByteRange::new(start, length)?;
            reply(hub.file_read_range(FileFor::Chat(chat_id), id, range).await?)
        }
        R::AttachmentRemove(attachments::AttachmentRemove { chat_id, id }, reply) => {
            hub.file_remove(FileFor::Chat(chat_id), id).await?;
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
        R::AccountSignInStart(asked, reply) => reply(hub.account_sign_in_start(asked).await?),
        R::AccountSignInFinish(asked, reply) => reply(hub.account_sign_in_finish(asked).await?),
        R::AccountSignInCancel(asked, reply) => {
            hub.account_sign_in_cancel(&asked.id);
            reply(())
        }
        R::AccountConnect(asked, reply) => reply(hub.account_connect(asked).await?),
        R::AccountDisconnect(accounts::AccountDisconnect { id }, reply) => reply(hub.account_disconnect(id).await?),
        R::GithubAccountConnect(asked, reply) => reply(hub.github_account_connect(asked).await?),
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
        R::ChatQuestionDraft(draft, reply) => reply(hub.draft_question(draft).await?),
        R::ChatQuestionAnswer(change, reply) => {
            hub.answer_question(change, None).await?;
            reply(())
        }
    })
}
