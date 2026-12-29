use std::fmt::Write as _;
use std::sync::Arc;

use protocol::attachment::{Attachment, AttachmentBytes, NewAttachment};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{AgentKind, PromptLine, Session, SessionId, Title, Workspace, WorkspaceId};
use protocol::prompt::Prompt;
use protocol::short_text::start_of;
use protocol::worker::one_off::OneOffsClient;
use protocol::worker::{TitleFor, TitleReply};
use tracing::warn;

use super::super::Hub;
use super::super::ready::ReadyWorkspace;
use crate::attachment_files::FileFor;
use crate::jobs::JobKind;
use crate::store::{Retitle, SessionLogin};
use crate::worker_link::worker_calls;

worker_calls!(OneOffsClient {
    TitleFor => title -> TitleReply,
});

/// Enough of a prompt to say what it's about. Past this it's usually a pasted log, which only costs more to send and
/// to ask about.
pub(super) const MOST_PROMPT_CHARS: usize = 4000;

/// A few images say what the work is about as well as more would. The CLI shrinks a big one first, so this keeps a
/// call well inside its timeout.
pub(super) const MOST_IMAGES: usize = 3;
pub(super) const MOST_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// What a model is told before a workspace's prompts, when it's asked to title the work again. Without it, a small
/// model names the newest prompt, joins two things with "and", or names a chore such as merging, which most
/// workspaces end with.
pub(super) const WORK_SO_FAR: &str = "The task is what all of these messages add up to. Someone sent them to an agent, oldest \
     first, while working on it. Name the one thing the work is about, as a whole, not its latest step, and without \
     joining two things with 'and'. Every task ends with committing, a pull request, a review, checks and merging, \
     so never mention those.";

impl Hub {
    pub(crate) async fn workspace_rename(&self, id: WorkspaceId, title: &str) -> Result<Workspace, ApiError> {
        let title = Title::typed(title)?;
        let edit = self.committing(move |store| store.retitle_workspace(&id, &title, Retitle::ByHand)).await?;
        Ok(self.publish_title(edit, HubNotice::Workspace))
    }

    pub(crate) async fn session_rename(&self, id: SessionId, title: &str) -> Result<Session, ApiError> {
        let title = Title::typed(title)?;
        let edit = self.committing(move |store| store.retitle_session(&id, &title, Retitle::ByHand)).await?;
        Ok(self.publish_title(edit, HubNotice::Session))
    }

    /// Waits for the title, so whoever asked hears why there's none. Only for a workspace that's ready, so asking never
    /// starts a worker for one that's archived or still being made.
    pub(crate) async fn workspace_regenerate_title(self: &Arc<Self>, id: WorkspaceId) -> Result<Workspace, ApiError> {
        let read = id.clone();
        let (workspace, chat, prompts, carried) = self
            .blocking(move |store| {
                let workspace = store.get_workspace(&read)?;
                let chat = store.list_sessions(&read)?.pop().map(|chat| (chat.agent, SessionLogin::of_record(&chat)));
                Ok((workspace, chat, store.workspace_prompt_lines(&read)?, store.workspace_prompt_images(&read)?))
            })
            .await?;
        let workspace = ReadyWorkspace::new(workspace)?.into_workspace();
        let images = self.read_images(chosen_images(carried)).await;
        // Prompts of only images have no words to list, so the model is told only what to make of the images.
        let asked = work_so_far(&prompts).or_else(|| (!images.is_empty()).then(|| WORK_SO_FAR.to_string()));
        let (Some((agent, on)), Some(asked)) = (chat, asked) else {
            let message =
                format!("nothing has been asked in {} yet, so there's nothing to title it from", workspace.name);
            return Err(ApiError::new(ErrorCode::Conflict, message));
        };
        let title = self.title_for(&id, agent, on, asked, images).await?;
        let (over, set) = (workspace.title, workspace.title_source);
        let retitled = self
            .blocking(move |store| {
                store.retitle_workspace(&id, &title, Retitle::Regenerated { over: over.as_ref(), set })
            })
            .await?;
        if retitled.changed {
            self.notify(HubNotice::Workspace(retitled.record.clone()));
        }
        Ok(retitled.record)
    }

    /// Doesn't wait for the generated title. A failure is only logged, since the prompt matters more than what it's
    /// called.
    pub(crate) async fn title_from_prompt(
        self: &Arc<Self>,
        session: &SessionId,
        workspace: &WorkspaceId,
        prompt: &Prompt<Attachment>,
    ) {
        let images = chosen_images(prompt.files.iter().map(|attachment| (session.clone(), attachment.clone())));
        let titled = match Title::from_first_line(&prompt.text) {
            Some(title) => self.title_from_first_line(session, workspace, title).await,
            None if !images.is_empty() => self.untitled(session, workspace).await,
            None => return,
        };
        let titled = match titled {
            Ok(titled) => titled,
            Err(e) => {
                warn!(name: "title.unmade", error = %e, "Couldn't title a chat or workspace from its prompt");
                return;
            }
        };
        if titled.session.is_some() || titled.workspace.is_some() {
            let asked = start_of(&prompt.text, MOST_PROMPT_CHARS).0.to_owned();
            let work = self.clone().generate_title(workspace.clone(), titled, asked, images);
            let _ = self.title_updates.initial.start(
                JobKind::FirstTitle,
                session.clone(),
                super::checking::CHECK,
                work,
                |_| async {},
            );
        }
    }

    pub(super) async fn title_from_first_line(
        &self,
        session: &SessionId,
        workspace: &WorkspaceId,
        title: Title,
    ) -> Result<Titled, ApiError> {
        let (session, workspace_id) = (session.clone(), workspace.clone());
        let (chat, titled_workspace) = self
            .blocking(move |store| {
                let chat = store.retitle_session(&session, &title, Retitle::FirstLine)?;
                Ok((chat, store.retitle_workspace(&workspace_id, &title, Retitle::FirstLine)?))
            })
            .await?;
        let titled = Titled {
            agent: chat.record.agent,
            on: SessionLogin::of_record(&chat.record),
            session: chat.changed.then(|| chat.record.id.clone()),
            workspace: titled_workspace.changed.then(|| workspace.clone()),
        };
        if titled_workspace.changed {
            self.notify(HubNotice::Workspace(titled_workspace.record));
        }
        if chat.changed {
            self.notify(HubNotice::Session(chat.record));
        }
        Ok(titled)
    }

    pub(super) async fn untitled(&self, session: &SessionId, workspace: &WorkspaceId) -> Result<Titled, ApiError> {
        let (session, workspace) = (session.clone(), workspace.clone());
        self.blocking(move |store| {
            let chat = store.get_session(&session)?.session;
            let untitled_workspace = store.get_workspace(&workspace)?.title.is_none();
            Ok(Titled {
                agent: chat.agent,
                on: SessionLogin::of_record(&chat),
                session: chat.title.is_none().then_some(chat.id),
                workspace: untitled_workspace.then_some(workspace),
            })
        })
        .await
    }

    /// Generates a title from `prompt`, and keeps it only where the prompt's first line still is, or there's still
    /// none, so a title typed meanwhile stays.
    pub(super) async fn generate_title(
        self: Arc<Self>,
        workspace: WorkspaceId,
        titled: Titled,
        prompt: String,
        images: Vec<(SessionId, Attachment)>,
    ) {
        let Ok(_permit) = self.title_updates.calls.acquire().await else { return };
        let images = self.read_images(images).await;
        if images.is_empty() && Title::from_first_line(&prompt).is_none() {
            warn!(
                name: "title.images_gone",
                workspace_id = %workspace,
                "Couldn't generate a title, as the hub no longer has the images of a prompt with no words"
            );
            return;
        }
        let prompt = self.with_headline(&workspace, prompt).await;
        let title = match self.title_for(&workspace, titled.agent, titled.on, prompt, images).await {
            Ok(title) => title,
            Err(e) => {
                warn!(name: "title.ungenerated", workspace_id = %workspace, code = ?e.code, "Couldn't generate a title");
                return;
            }
        };
        let replaced = self
            .blocking(move |store| {
                // The workspace first, so once the chat has its title, the workspace's is settled too.
                let workspace = match &titled.workspace {
                    Some(id) => Some(store.retitle_workspace(id, &title, Retitle::Generated)?),
                    None => None,
                };
                let chat = match &titled.session {
                    Some(id) => Some(store.retitle_session(id, &title, Retitle::Generated)?),
                    None => None,
                };
                Ok((workspace, chat))
            })
            .await;
        match replaced {
            Ok((workspace, chat)) => {
                let shared = workspace.as_ref().is_some_and(|edit| edit.changed);
                if let Some(workspace) = workspace.filter(|w| w.changed) {
                    self.notify(HubNotice::Workspace(workspace.record));
                }
                if let Some(chat) = chat.filter(|c| c.changed) {
                    if !shared {
                        self.chat_title_changed(&chat.record, None);
                    }
                    self.notify(HubNotice::Session(chat.record));
                }
            }
            Err(e) => {
                warn!(name: "title.unsaved", workspace_id = %workspace, error = %e, "Couldn't save a generated title");
            }
        }
    }

    /// The answer is kept only as a [`Title`], since a model can answer anything. A title call puts the chat on no
    /// login, which only its launches do.
    pub(super) async fn title_for(
        self: &Arc<Self>,
        workspace: &WorkspaceId,
        agent: AgentKind,
        on: SessionLogin,
        prompt: String,
        images: Vec<NewAttachment>,
    ) -> Result<Title, ApiError> {
        let link = self.ensure_worker(workspace).await?;
        let login = self.login_for(agent, on).await?.map(|handed| handed.login);
        let cli_source = self.cli_source(workspace, agent).await?;
        let held = if images.is_empty() { None } else { Some(link.hold(images)?) };
        let (images, _offer) = held.unzip();
        let title = link.call(TitleFor { agent, cli_source, prompt, images, login }).await?.title;
        Title::from_first_line(&title).ok_or_else(|| ApiError::new(ErrorCode::Worker, "the worker gave an empty title"))
    }

    /// One the hub no longer has, or can't read, is left out, since a title from only the words is better than none.
    pub(super) async fn read_images(&self, chosen: Vec<(SessionId, Attachment)>) -> Vec<NewAttachment> {
        let mut images = Vec::with_capacity(chosen.len());
        for (session, attachment) in chosen {
            match self.attachment_files.read(&FileFor::Session(session.clone()), &attachment.id).await {
                Ok(Some(bytes)) => images.push(NewAttachment { attachment, data: AttachmentBytes::new(bytes) }),
                Ok(None) => {}
                Err(e) => {
                    warn!(
                        name: "title.image_unread",
                        session_id = %session,
                        attachment = %attachment.id,
                        error = %e,
                        "Couldn't read an image to title from"
                    );
                }
            }
        }
        images
    }
}

/// Oldest first, passing over one too big for the bytes left, so the first prompt's, which set the task, go first.
pub(super) fn chosen_images(
    carried: impl IntoIterator<Item = (SessionId, Attachment)>,
) -> Vec<(SessionId, Attachment)> {
    let mut room = MOST_IMAGE_BYTES;
    let fits = |(_, attachment): &(SessionId, Attachment)| {
        let fits = attachment.media_type.is_bitmap() && attachment.size_bytes <= room;
        if fits {
            room -= attachment.size_bytes;
        }
        fits
    };
    carried.into_iter().filter(fits).take(MOST_IMAGES).collect()
}

/// Leaves out what the hub wrote, such as the answer to a proposal, and keeps what the person or another chat's agent
/// wrote. `None` if nothing was typed. Past [`MOST_PROMPT_CHARS`], it's the first prompt, which set the task, and the
/// newest that fit, which say where it went.
pub(super) fn work_so_far(prompts: &[PromptLine]) -> Option<String> {
    let written = prompts.iter().filter(|line| line.author().is_written());
    let typed: Vec<&str> = written.map(PromptLine::text).filter(|text| !text.is_empty()).collect();
    let (first, later) = typed.split_first()?;
    let mut room = MOST_PROMPT_CHARS.saturating_sub(first.chars().count());
    let fits = |text: &&&str| {
        let fits = text.chars().count() <= room;
        room = room.saturating_sub(text.chars().count());
        fits
    };
    let newest = later.iter().rev().take_while(fits).count();
    let left_out = later.len() - newest;
    let mut asked = format!("{WORK_SO_FAR}\n\n1. {first}");
    if left_out > 0 {
        asked.push_str("\n…");
    }
    for (place, text) in later.iter().enumerate().skip(left_out) {
        // Writing to a string can't fail.
        let _ = write!(asked, "\n{}. {text}", place + 2);
    }
    Some(asked)
}

pub(super) struct Titled {
    pub(super) agent: AgentKind,
    pub(super) on: SessionLogin,
    pub(super) session: Option<SessionId>,
    pub(super) workspace: Option<WorkspaceId>,
}
