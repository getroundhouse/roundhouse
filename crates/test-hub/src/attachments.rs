use hub::FileFor;
use protocol::attachment::{Attachment, AttachmentBytes, MediaType};
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::McpContent;
use protocol::client::attachments::AttachmentAdd;
use protocol::client::drafts::{NewWorkspaceDraftFileAdd, NewWorkspaceDraftKeep};
use protocol::event::{ChatEvent, ContentBlock, EventBody};
use protocol::model::{AttachmentId, ChatId, NewWorkspaceDraft, NewWorkspaceDraftToKeep, ProposalRevision};

use crate::harness::TestHub;
use crate::runtime;

/// The files and images the hub keeps for chats and the new-workspace dialog.
pub struct AttachmentsHandle<'a>(&'a TestHub);

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on attachment fixture failures")]
impl AttachmentsHandle<'_> {
    /// Keeps `bytes` as the file `id` for any chat, event, proposal or draft that names `id` from now on, and adds it
    /// to each chat there is already, as a client sending it would, named for its ID.
    pub fn add(&self, id: AttachmentId, bytes: Vec<u8>) {
        let fallback = Attachment {
            id: id.clone(),
            name: format!("{id}.bin"),
            media_type: MediaType::sniff(&bytes),
            size_bytes: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
        };
        for workspace in self.0.workspaces() {
            for chat in self.0.chats(&workspace.id) {
                self.add_to_chat(&chat.id, &fallback, bytes.clone());
            }
        }
        self.0.attachment_bytes.lock().insert(id, bytes);
    }

    /// Adds `attachment` to `chat` with `bytes`, as a client sending it does.
    pub fn add_to_chat(&self, chat: &ChatId, attachment: &Attachment, bytes: Vec<u8>) {
        let Attachment { id, name, media_type, .. } = attachment.clone();
        let data = AttachmentBytes::new(bytes);
        self.0.ask(AttachmentAdd { chat_id: chat.clone(), id, name, media_type, data }).unwrap();
    }

    /// Keeps `attachment` in `chat` with `bytes`, as the hub keeps an image an agent's tool or text gives it.
    pub fn add_from_agent(&self, chat: &ChatId, attachment: &Attachment, bytes: Vec<u8>) {
        let data = AttachmentBytes::new(bytes);
        runtime::block_on(self.0.hub.keep_file_from_agent(chat, attachment, data)).unwrap();
    }

    /// Adds `attachment` to the new-workspace dialog with `bytes`, as a client sending it does.
    pub fn add_to_draft(&self, attachment: &Attachment, bytes: Vec<u8>) {
        let Attachment { id, name, media_type, .. } = attachment.clone();
        self.0.ask(NewWorkspaceDraftFileAdd { id, name, media_type, data: AttachmentBytes::new(bytes) }).unwrap();
    }

    pub fn count_in_chat(&self, chat: &ChatId) -> usize {
        self.0.files.attachments.count_for(&FileFor::Chat(chat.clone()))
    }

    /// Drops the stored bytes of every new-workspace draft attachment without altering SQLite rows.
    pub fn lose_draft_bytes(&self) {
        self.0.files.attachments.clear_for(&FileFor::NewWorkspace);
    }
}

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on attachment fixture failures")]
impl TestHub {
    pub fn attachments(&self) -> AttachmentsHandle<'_> {
        AttachmentsHandle(self)
    }

    /// Keeps the new-workspace dialog's draft as a client does, with each of its files added first. Each file's bytes
    /// are those [`AttachmentsHandle::add`] was given.
    pub fn set_new_workspace_draft(&self, draft: &NewWorkspaceDraft) -> NewWorkspaceDraft {
        for file in &draft.files {
            let bytes = self.attachment_bytes.lock().get(&file.id).cloned();
            let bytes = bytes.unwrap_or_else(|| panic!("{} has no bytes: give them with attachments().add", file.id));
            self.attachments().add_to_draft(file, bytes);
        }
        let draft = NewWorkspaceDraftToKeep {
            agent: draft.agent,
            level_id: draft.level_id,
            speed: draft.speed.clone(),
            project_id: draft.project_id.clone(),
            repository_id: draft.repository_id.clone(),
            text: draft.text.clone(),
            files: draft.files.iter().map(|file| file.id.clone()).collect(),
            model: draft.model.clone(),
            effort: draft.effort.clone(),
            mode: draft.mode,
            provider: draft.provider.clone(),
        };
        self.ask(NewWorkspaceDraftKeep { draft }).unwrap()
    }

    pub(crate) fn sync_event_attachments(&self, chat_id: &ChatId, events: &[ChatEvent]) {
        let map = self.attachment_bytes.lock().clone();
        if map.is_empty() {
            return;
        }
        for event in events {
            match &event.body {
                EventBody::UserPrompt { prompt, .. } => {
                    for file in &prompt.files {
                        if let Some(bytes) = map.get(&file.id) {
                            self.attachments().add_to_chat(chat_id, file, bytes.clone());
                        }
                    }
                }
                EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } => {
                    for block in blocks {
                        match block {
                            ContentBlock::Text { images, .. } => {
                                for linked in images {
                                    if let Some(bytes) = map.get(&linked.attachment.id) {
                                        self.attachments().add_from_agent(chat_id, &linked.attachment, bytes.clone());
                                    }
                                }
                            }
                            ContentBlock::CallResult { output, images, .. } => {
                                for file in images {
                                    if let Some(bytes) = map.get(&file.id) {
                                        self.attachments().add_from_agent(chat_id, file, bytes.clone());
                                    }
                                }
                                match output {
                                    CallOutput::Image { image, .. } => {
                                        if let Some(bytes) = map.get(&image.id) {
                                            self.attachments().add_from_agent(chat_id, image, bytes.clone());
                                        }
                                    }
                                    CallOutput::Mcp { content, .. } => {
                                        for item in content {
                                            if let McpContent::Image { image } = item
                                                && let Some(bytes) = map.get(&image.id)
                                            {
                                                self.attachments().add_from_agent(chat_id, image, bytes.clone());
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Keeps the images of each of a proposal's revisions with its chat, as the agent's making them does.
    pub(crate) fn sync_proposal_attachments(&self, chat: &ChatId, revisions: &[ProposalRevision]) {
        let map = self.attachment_bytes.lock().clone();
        if map.is_empty() {
            return;
        }
        for linked in revisions.iter().flat_map(|revision| &revision.images) {
            if let Some(bytes) = map.get(&linked.attachment.id) {
                self.attachments().add_from_agent(chat, &linked.attachment, bytes.clone());
            }
        }
    }
}
