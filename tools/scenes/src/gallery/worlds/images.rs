use protocol::attachment::{Attachment, MediaType};
use protocol::model::{AttachmentId, SessionStatus};
use spec_screens::chats;
use test_hub::TestHub;

use super::sidebar;
use crate::gallery::{file_chats, pictures, typed_chats};

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in super::super) fn attachments() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    let shot = pictures::badge(450, true);
    let attached = [
        ("shot-1", "Screenshot 2026-11-01 at 10.24.png", MediaType::Png, shot),
        ("log-1", "layout.log", MediaType::Text, chats::LAYOUT_LOG.as_bytes().to_vec()),
    ];
    let mut carried = Vec::new();
    let mut payloads = Vec::new();
    for (id, name, media_type, data) in attached {
        let size_bytes = u64::try_from(data.len()).unwrap();
        let attachment = Attachment { id: AttachmentId::from(id), name: name.to_string(), media_type, size_bytes };
        carried.push(attachment.clone());
        payloads.push((attachment, data));
    }
    let chat = hub.chat(&focus, SessionStatus::Idle, chats::attached(carried));
    for (attachment, data) in payloads {
        hub.attachments().add_to_session(&chat, &attachment, data);
    }
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in super::super) fn read_image() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    // Short enough that the call it opens from stays in sight above it, under the composer.
    let shot = pictures::badge(300, true);
    let size_bytes = u64::try_from(shot.len()).unwrap();
    let image = Attachment {
        id: AttachmentId::from("read-1"),
        name: "image".to_string(),
        media_type: MediaType::Png,
        size_bytes,
    };
    let chat = hub.chat(&focus, SessionStatus::Idle, file_chats::read_image(image.clone()));
    hub.attachments().add_from_agent(&chat, &image, shot);
    hub
}

pub(in super::super) fn made_image() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    let (looked_at, made) = codex_images(&hub);
    let chat = hub.chat(&focus, SessionStatus::Idle, typed_chats::images(looked_at.clone(), made.clone()));
    hub.attachments().add_from_agent(&chat, &looked_at, pictures::signal_board());
    hub.attachments().add_from_agent(&chat, &made, pictures::signal_at_caution());
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in super::super) fn codex_images(hub: &TestHub) -> (Attachment, Attachment) {
    let kept = |id: &str, name: &str, bytes: Vec<u8>| {
        let size_bytes = u64::try_from(bytes.len()).unwrap();
        let image =
            Attachment { id: AttachmentId::from(id), name: name.into(), media_type: MediaType::Png, size_bytes };
        hub.attachments().add(image.id.clone(), bytes);
        image
    };
    (
        kept("look-1", "signal-board.png", pictures::signal_board()),
        kept("make-1", "ig_0a1b2c.png", pictures::signal_at_caution()),
    )
}
