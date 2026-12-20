use protocol::attachment::{Attachment, MediaType};
use protocol::event::{ContentBlock, EventBody, LinkedImage, SkippedImage};
use protocol::model::SessionStatus;
use spec_screens::chats;
use test_hub::events::{first_turn, replied, text, user_prompt};
use test_hub::{TestHub, WorktreeTexts};

use super::frame::{CHAT, FILE};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::chat_world;

const CONFIG: &str = "/Users/ada/.codex/config.toml";
const SKILL: &str = "/Users/ada/.agents/skills/release-notes/SKILL.md";

fn at(path: &str, contents: &str) -> TestHub {
    let reply = format!("[Here it is]({path}).");
    let hub = chat_world(SessionStatus::Idle, chats::answered("Where is that file?", &reply));
    let files = WorktreeTexts::default();
    files.write(path, contents);
    hub.set_worktree_texts(files);
    hub
}

fn config() -> TestHub {
    at(
        CONFIG,
        r#"# Default settings
model = "gpt-5.4"
model_reasoning_effort = "high"
personality = "pragmatic"

[features]
multi_agent = true

[profiles.review]
approval_policy = "on-request"
sandbox_mode = "read-only"

[profiles.build]
approval_policy = "on-request"
sandbox_mode = "workspace-write"

[sandbox_workspace_write]
network_access = false
"#,
    )
}

fn skill() -> TestHub {
    at(
        SKILL,
        "# Release notes

Write a short release note for each change a person will notice.

## Before you start

- Check the tag for the last release.
- Read the merged pull requests and their linked issues.
- Group changes by what a person can do.

## Writing the notes

Start each item with the action or result. Name the part of the app where the change appears.
",
    )
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn skipped() -> TestHub {
    let address = "/tmp/settings-full.png";
    let setting = "/tmp/wake-setting.png";
    let reply = format!(
        "The new setting keeps the Mac awake while an agent works. Here it is turned on.\n\n\
         ![Keep awake]({setting})\n\nThe full settings window is below.\n\n![Full window]({address})"
    );
    assert_eq!(reply.find("!["), Some(81));
    let bytes = super::pictures::setting(true);
    let attachment = Attachment {
        id: "kept-setting".into(),
        name: "wake-setting.png".into(),
        media_type: MediaType::Png,
        size_bytes: u64::try_from(bytes.len()).unwrap(),
    };
    let mut event = text("msg-1", &reply);
    let EventBody::Assistant { blocks, .. } = &mut event else { unreachable!() };
    let ContentBlock::Text { images, skipped_images, .. } = &mut blocks[0] else { unreachable!() };
    images.push(LinkedImage { address: setting.into(), attachment: attachment.clone() });
    skipped_images
        .push(SkippedImage { address: address.into(), message: "settings-full.png exceeds the 32 MiB limit".into() });
    let events = first_turn(
        user_prompt("Show me the new setting and where it sits in Settings."),
        [event, replied(&reply, 9, 0.05)],
    );
    let hub = chat_world(SessionStatus::Idle, events);
    hub.attachments().add_from_agent(&hub.last_session_id().unwrap(), &attachment, bytes);
    hub
}

pub(super) const SCREENS: &[Screen] = &[
    Screen {
        name: "outside-read",
        hub: Some(config),
        frame: FILE,
        steps: &[
            Step::OnAPairedHub("Studio"),
            Step::Select(FOCUS),
            Step::FollowFile(CONFIG),
            Step::WaitFor("outside-edit"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "outside-edit",
        hub: Some(config),
        frame: FILE,
        steps: &[
            Step::OnAPairedHub("Studio"),
            Step::Select(FOCUS),
            Step::FollowFile(CONFIG),
            Step::Click("outside-edit"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "outside-typed",
        hub: Some(config),
        frame: FILE,
        steps: &[
            Step::OnAPairedHub("Studio"),
            Step::Select(FOCUS),
            Step::FollowFile(CONFIG),
            Step::Click("outside-edit"),
            Step::Press("end"),
            Step::Type(" for new chats"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "outside-skill",
        hub: Some(skill),
        frame: FILE,
        steps: &[
            Step::OnAPairedHub("Studio"),
            Step::Select(FOCUS),
            Step::FollowFile(SKILL),
            Step::WaitFor("outside-edit"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "outside-source",
        hub: Some(skill),
        frame: FILE,
        steps: &[
            Step::OnAPairedHub("Studio"),
            Step::Select(FOCUS),
            Step::FollowFile(SKILL),
            Step::Click("outside-edit"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "reply-image-skipped",
        hub: Some(skipped),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::WaitFor("linked-image/81")],
    },
];
