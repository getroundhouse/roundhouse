use std::collections::{HashMap, HashSet};

use hub::store::AddedBy;
use hub::{FileFor, Hub};
use protocol::attachment::{Attachment, MediaType};
use protocol::event::{ContentBlock, EventBody};
use protocol::model::AttachmentId;

use super::types::World;

/// Seeds `world.attachments` into both SQLite (`attachments` / `new_workspace_draft_files`) and in-memory
/// `AttachmentFiles`, inferring each attachment's owner and `MediaType` from where the world references it.
pub(super) fn seed_attachments(hub: &Hub, world: &World) {
    let mut owners: HashMap<AttachmentId, Vec<(FileFor, Attachment, AddedBy)>> = HashMap::new();
    if let Some(draft) = &world.new_workspace_draft {
        for file in &draft.files {
            owners.entry(file.id.clone()).or_default().push((FileFor::NewWorkspace, file.clone(), AddedBy::Client));
        }
    }
    for session in &world.sessions {
        let kept_for = FileFor::Session(session.id.clone());
        for file in &session.draft.files {
            owners.entry(file.id.clone()).or_default().push((kept_for.clone(), file.clone(), AddedBy::Client));
        }
        for queued in &session.queued {
            for file in &queued.prompt.files {
                owners.entry(file.id.clone()).or_default().push((kept_for.clone(), file.clone(), AddedBy::Client));
            }
        }
        if let Some(proposals) = world.proposals.get(&session.id) {
            for proposal in proposals {
                for linked in &proposal.current.images {
                    let file = &linked.attachment;
                    owners.entry(file.id.clone()).or_default().push((kept_for.clone(), file.clone(), AddedBy::Agent));
                }
            }
        }
        if let Some(log) = world.logs.get(&session.id) {
            for event in log {
                collect_event_attachments(&kept_for, &event.body, &mut owners);
            }
        }
    }

    for (id, bytes) in &world.attachments {
        let mut seeded_for = HashSet::new();
        if let Some(entries) = owners.get(id) {
            for (kept_for, attachment, by) in entries {
                if seeded_for.insert(kept_for.clone()) {
                    record_one(hub, kept_for, attachment, *by, bytes);
                }
            }
        } else {
            let fallback = fallback_attachment(id, bytes);
            record_one(hub, &FileFor::NewWorkspace, &fallback, AddedBy::Client, bytes);
            for session in &world.sessions {
                record_one(hub, &FileFor::Session(session.id.clone()), &fallback, AddedBy::Client, bytes);
            }
        }
    }
}

#[expect(clippy::unwrap_used, reason = "seeding in-memory test fixtures panics loudly on failure")]
fn record_one(hub: &Hub, kept_for: &FileFor, attachment: &Attachment, by: AddedBy, bytes: &[u8]) {
    match kept_for {
        FileFor::NewWorkspace => {
            hub.store().add_new_workspace_draft_file(attachment).unwrap();
        }
        FileFor::Session(session_id) => {
            hub.store().add_attachment(session_id, attachment, by).unwrap();
        }
    }
    hub.seed_attachment(kept_for.clone(), attachment.id.clone(), bytes.to_vec()).unwrap();
}

fn collect_event_attachments(
    kept_for: &FileFor,
    body: &EventBody,
    owners: &mut HashMap<AttachmentId, Vec<(FileFor, Attachment, AddedBy)>>,
) {
    match body {
        EventBody::UserPrompt { prompt, .. } => {
            for file in &prompt.files {
                owners.entry(file.id.clone()).or_default().push((kept_for.clone(), file.clone(), AddedBy::Client));
            }
        }
        EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } => {
            for block in blocks {
                match block {
                    ContentBlock::Text { images, .. } => {
                        for linked in images {
                            let file = &linked.attachment;
                            owners.entry(file.id.clone()).or_default().push((
                                kept_for.clone(),
                                file.clone(),
                                AddedBy::Agent,
                            ));
                        }
                    }
                    ContentBlock::CallResult { images, .. } => {
                        for file in images {
                            owners.entry(file.id.clone()).or_default().push((
                                kept_for.clone(),
                                file.clone(),
                                AddedBy::Agent,
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn fallback_attachment(id: &AttachmentId, bytes: &[u8]) -> Attachment {
    let media_type = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        MediaType::Png
    } else if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        MediaType::Webm
    } else if bytes.starts_with(b"\xFF\xD8\xFF") {
        MediaType::Jpeg
    } else if bytes.starts_with(b"GIF8") {
        MediaType::Gif
    } else {
        MediaType::Other
    };
    Attachment {
        id: id.clone(),
        name: format!("{id}.bin"),
        media_type,
        size_bytes: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
    }
}
