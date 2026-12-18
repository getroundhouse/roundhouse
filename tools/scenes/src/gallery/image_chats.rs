use protocol::attachment::{Attachment, MediaType};
use protocol::event::LinkedImage;
use protocol::model::{AttachmentId, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{first_turn, replied, text_pointing, user_prompt};

use super::pictures;
use super::worlds::chat_world;

const AFTER: &str = "docs/screens/board-after.png";

/// Known by where it starts in the reply, as the other two drawn here are.
pub(super) const AFTER_DRAWN: &str = "linked-image/91";

pub(super) const DIAGRAM_DRAWN: &str = "diagram/44";

pub(super) const NOT_DRAWN_SHOWN: &str = "diagram/42";

pub(super) const VIDEO_DRAWN: &str = "linked-image/91";

const RECORDING: &str = ".context/recordings/setting-up.webm";

const OFF: &str = "docs/screens/wake-off.png";
const ON: &str = "docs/screens/wake-on.png";

pub(super) fn pointed() -> TestHub {
    let reply = format!(
        "The board reads each signal's own aspect now, so the fourth shows red while it's at stop.\n\n\
         ![The board after the fix]({AFTER})\n\nThe screenshot is in `docs/screens/`, beside the design."
    );
    let drawn = reply.find("![").map(|starts| format!("linked-image/{starts}"));
    assert_eq!(drawn.as_deref(), Some(AFTER_DRAWN), "the screenshot is known by where it starts in the reply");
    let prompt = "Fix the board so a signal at stop shows red, and show me how it looks after.";
    pointing(prompt, &reply, vec![(AFTER, MediaType::Png, pictures::signal_board())])
}

pub(super) fn pointed_at_a_video() -> TestHub {
    let reply = format!(
        "Setup's progress shows in the chat now, as each step starts and ends. Here it is running:\n\n\
         ![A workspace setting up]({RECORDING})\n\nThe recording is in `.context/recordings/`."
    );
    let drawn = reply.find("![").map(|starts| format!("linked-image/{starts}"));
    assert_eq!(drawn.as_deref(), Some(VIDEO_DRAWN), "the recording is known by where it starts in the reply");
    let prompt = "Show setup's progress in the chat, and record it running.";
    pointing(prompt, &reply, vec![(RECORDING, MediaType::Webm, video::fixtures::RECORDING_WEBM.to_vec())])
}

/// One per line, with no empty line between them, which Markdown reads as one paragraph.
pub(super) fn pointed_on_lines() -> TestHub {
    let reply = format!(
        "Keeping the Mac awake is a setting now, under the hub's settings. Off, then on:\n\n\
         ![The setting off]({OFF})\n![The setting on]({ON})\n\nBoth screenshots are in `docs/screens/`."
    );
    let prompt = "Add a setting for keeping the Mac awake, and show me how it looks off and on.";
    pointing(
        prompt,
        &reply,
        vec![(OFF, MediaType::Png, pictures::setting(false)), (ON, MediaType::Png, pictures::setting(true))],
    )
}

pub(super) fn pointed_among_words() -> TestHub {
    let reply = format!(
        "Keeping the Mac awake is a setting now. Turned on, its row reads ![The setting on]({ON}) in the \
         hub's settings, and the screenshot is in `docs/screens/`."
    );
    let prompt = "Add a setting for keeping the Mac awake, and show me how its row looks.";
    pointing(prompt, &reply, vec![(ON, MediaType::Png, pictures::setting(true))])
}

pub(super) fn diagrammed() -> TestHub {
    let reply = "Here's how a prompt reaches the agent now:\n\n\
                 ```mermaid\n\
                 flowchart LR\n  \
                   P[Prompt] --> Q{Agent working?}\n  \
                   Q -->|No| S[Sent at once]\n  \
                   Q -->|Yes| T[Steers its turn]\n  \
                   T -.->|Refused| W[Waits for the turn to end]\n  \
                   style S fill:#d4edda,color:#155724\n  \
                   style T fill:#bde2ff\n  \
                   style W fill:#fff3cd,color:#856404\n\
                 ```\n\n\
                 The hub decides, so every client sends a prompt the same way.";
    let drawn = reply.find("```").map(|starts| format!("diagram/{starts}"));
    assert_eq!(drawn.as_deref(), Some(DIAGRAM_DRAWN), "the diagram is known by where it starts in the reply");
    pointing("How does a prompt reach the agent now? Draw it.", reply, Vec::new())
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(super) fn pointing(prompt: &str, reply: &str, kept: Vec<(&str, MediaType, Vec<u8>)>) -> TestHub {
    let attachment = |(address, media_type, bytes): &(&str, MediaType, Vec<u8>)| Attachment {
        id: AttachmentId::from(format!("kept-{}", address.replace(['/', '.'], "-"))),
        name: address.rsplit('/').next().unwrap_or(address).into(),
        media_type: *media_type,
        size_bytes: u64::try_from(bytes.len()).unwrap(),
    };
    let images: Vec<LinkedImage> =
        kept.iter().map(|kept| LinkedImage { address: kept.0.to_string(), attachment: attachment(kept) }).collect();
    let attachments: Vec<Attachment> = images.iter().map(|image| image.attachment.clone()).collect();
    let events = first_turn(user_prompt(prompt), [text_pointing("msg-1", reply, images), replied(reply, 9, 0.05)]);
    let hub = chat_world(SessionStatus::Idle, events);
    let chat = hub.last_session_id().unwrap();
    for (file, (_, _, bytes)) in attachments.into_iter().zip(kept) {
        hub.attachments().add_from_agent(&chat, &file, bytes);
    }
    hub
}

/// Its second edge's label is quoted only in part, which Mermaid refuses.
pub(super) fn not_drawn() -> TestHub {
    let reply = "Here's where a train's route is checked:\n\n\
                 ```mermaid\n\
                 flowchart LR\n  \
                   R[Route asked for] --> S{Signals clear?}\n  \
                   S -- \"yes\", and points set --> G[Green aspect]\n  \
                   S -->|No| H[Held at the signal]\n\
                 ```\n\n\
                 The depot asks the same check before a train leaves.";
    let drawn = reply.find("```").map(|starts| format!("diagram/{starts}"));
    assert_eq!(drawn.as_deref(), Some(NOT_DRAWN_SHOWN), "the diagram is known by where it starts in the reply");
    pointing("Where does a train's route get checked? Draw it.", reply, Vec::new())
}
