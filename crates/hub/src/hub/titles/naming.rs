use std::fmt::Write as _;
use std::sync::Arc;

use protocol::attachment::{Attachment, AttachmentBytes, NewAttachment};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{ChatId, PromptLine, Title, Workspace, WorkspaceId};
use protocol::prompt::Prompt;
use protocol::short_text::start_of;
use tracing::warn;

use super::super::ready::ReadyWorkspace;
use super::super::{ChatKey, Hub, ModelContext};
use super::answers;
use crate::attachment_files::FileFor;
use crate::store::titles::updates::{ChatInput, TitleAuthor};
use crate::store::{Chat, Retitle};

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

    /// Waits for the title, so whoever asked hears why there's none. Only for a workspace that's ready, so asking never
    /// starts a worker for one that's archived or still being made.
    pub(crate) async fn workspace_regenerate_title(self: &Arc<Self>, id: WorkspaceId) -> Result<Workspace, ApiError> {
        let read = id.clone();
        let (workspace, chat, prompts, carried) = self
            .blocking(move |store| {
                let workspace = store.get_workspace(&read)?;
                let chat = store.chats(&read)?.last().map(|chat| store.chat_login(&chat.id)).transpose()?;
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
        let selection = self.title_selection(ModelContext::Workspace(id.clone()), Some(agent)).await?;
        let prompt = Prompt::carrying(asked, images);
        let raw = self.ask_for_title(&id, on, selection, answers::WORKSPACE, prompt).await?;
        let title = answers::workspace(&raw)
            .ok()
            .flatten()
            .ok_or_else(|| ApiError::new(ErrorCode::Worker, "The model gave no workspace title."))?;
        let (over, set) = (workspace.title, workspace.title_source);
        let retitled = self
            .blocking(move |store| {
                store.retitle_workspace(&id, &title, Retitle::Regenerated { over: over.as_ref(), set })
            })
            .await?;
        Ok(self.publish_title(retitled, HubNotice::Workspace))
    }

    /// Show a first line immediately, without waiting for the model to name the work.
    pub(crate) async fn title_from_prompt(
        self: &Arc<Self>,
        chat: &ChatId,
        workspace: &WorkspaceId,
        prompt: &Prompt<Attachment>,
    ) {
        let images = chosen_images(prompt.files.iter().map(|attachment| (chat.clone(), attachment.clone())));
        let first_line = Title::from_first_line(&prompt.text);
        if first_line.is_none() && images.is_empty() {
            return;
        }
        match self.first_targets(chat.clone(), workspace.clone(), first_line).await {
            Ok(Some((chat, author, name_workspace))) => {
                let input = ChatInput::first(&chat, start_of(&prompt.text, MOST_PROMPT_CHARS).0.to_owned());
                let key = ChatKey { workspace_id: chat.workspace_id, chat_id: chat.id };
                self.first_title(&key, author, input, images, name_workspace);
            }
            Ok(None) => {}
            Err(e) => {
                warn!(name: "title.unmade", error = %e, "Couldn't title a chat or workspace from its prompt");
            }
        }
    }

    /// A prompt with only images has no first line to publish. In either case, ask once if either title is missing.
    async fn first_targets(
        &self,
        id: ChatId,
        workspace: WorkspaceId,
        first_line: Option<Title>,
    ) -> Result<Option<(Chat, TitleAuthor, bool)>, ApiError> {
        let (target, space) = self
            .blocking(move |store| {
                let (chat, needed, space) = if let Some(title) = first_line {
                    let chat = store.retitle_chat(&id, &title, Retitle::FirstLine)?;
                    let space = store.retitle_workspace(&workspace, &title, Retitle::FirstLine)?;
                    (chat.record, chat.changed, space)
                } else {
                    let chat = store.chat(&id)?;
                    let empty = chat.title.is_none();
                    let space = crate::store::Retitled { record: store.get_workspace(&workspace)?, changed: false };
                    (chat, empty, space)
                };
                let name_workspace = space.changed || space.record.title.is_none();
                let target = if needed || name_workspace {
                    Some((chat, store.title_author(&id)?, name_workspace))
                } else {
                    None
                };
                Ok((target, space))
            })
            .await?;
        self.publish_title(space, HubNotice::Workspace);
        Ok(target)
    }

    /// One the hub no longer has, or can't read, is left out, since a title from only the words is better than none.
    pub(super) async fn read_images(&self, chosen: Vec<(ChatId, Attachment)>) -> Vec<NewAttachment> {
        let mut images = Vec::with_capacity(chosen.len());
        for (chat, attachment) in chosen {
            match self.attachment_files.read(&FileFor::Chat(chat.clone()), &attachment.id).await {
                Ok(Some(bytes)) => images.push(NewAttachment { attachment, data: AttachmentBytes::new(bytes) }),
                Ok(None) => {}
                Err(e) => {
                    warn!(
                        name: "title.image_unread",
                        chat_id = %chat,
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
pub(super) fn chosen_images(carried: impl IntoIterator<Item = (ChatId, Attachment)>) -> Vec<(ChatId, Attachment)> {
    let mut room = MOST_IMAGE_BYTES;
    let fits = |(_, attachment): &(ChatId, Attachment)| {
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
