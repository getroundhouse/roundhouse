//! What the hub keeps, refuses and gives the agent of a file is proved in its own tests in `hub/attachments/`, and
//! which images a reply names in the worker's tests, in `linked_images/`.

#![cfg(test)]

use std::path::PathBuf;

use client_core::Connection;
use protocol::attachment::{Attachment, AttachmentBytes, MediaType};
use protocol::event::{ContentBlock, EventBody, LinkedImage};
use protocol::model::{AttachmentId, Seq, SessionId};
use protocol::prompt::Prompt;

use crate::support::{TestDaemon, assistant_text, git, wait_for_turn_end};

/// Enough of a PNG for anything that only looks at how it starts, which is all the hub and the fake agent do.
pub(crate) fn png(len: usize) -> Vec<u8> {
    let mut bytes = protocol::fixtures::PNG.to_vec();
    bytes.resize(len, 7);
    bytes
}

fn add(
    client: &Connection,
    session: &SessionId,
    id: &str,
    name: &str,
    media_type: MediaType,
    data: &[u8],
) -> Attachment {
    client.attachment_add(session, &AttachmentId::from(id), name, media_type, data.to_vec()).unwrap()
}

#[test]
fn every_file_goes_in_the_worktree_and_the_agent_is_given_what_it_can_take_in_the_prompt() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    let worktree = PathBuf::from(workspace.path.unwrap());
    let shot = add(&client, &session.id, "a1", "/Users/someone/Desktop/shot.png", MediaType::Png, &png(300));
    let log = add(&client, &session.id, "a2", "build.log", MediaType::Text, b"error at line 42\nmore");
    let archive = add(&client, &session.id, "a3", "logs.zip", MediaType::Other, b"PK\x03\x04");
    let long_log = add(&client, &session.id, "a4", "long.log", MediaType::Text, &vec![b'a'; 40_000]);

    let carried = vec![shot.clone(), log.clone(), archive, long_log];
    let ids = carried.iter().map(|a| a.id.clone()).collect();
    client.session_prompt_with(&session.id, None, Prompt::carrying("attached", ids)).unwrap();

    let events = wait_for_turn_end(&client, &session.id, 1);
    assert_eq!(
        assistant_text(&events),
        "attached: image/png 300 bytes | shot.png: on disk, 300 bytes | build.log: error at line 42 \
         | logs.zip: on disk, 4 bytes | long.log: on disk, 40000 bytes"
    );
    let recorded = events.iter().find_map(|e| match &e.body {
        EventBody::UserPrompt { prompt: Prompt { files: attachments, .. }, .. } => Some(attachments.clone()),
        _ => None,
    });
    assert_eq!(recorded, Some(carried));
    assert_eq!(shot.name, "shot.png", "only the file's own name is kept");
    let folder = worktree.join(".context/attachments");
    assert_eq!(std::fs::read(folder.join("build.log")).unwrap(), b"error at line 42\nmore");
    assert_eq!(std::fs::read(folder.join("shot.png")).unwrap(), png(300));
    assert_eq!(git(&worktree, &["status", "--porcelain", "--untracked-files=all"]), "", "git never sees them");
}

fn linked(events: &[protocol::event::SessionEvent]) -> Vec<Vec<LinkedImage>> {
    let texts = events.iter().filter_map(|e| match &e.body {
        EventBody::Assistant { blocks, .. } => blocks.iter().find_map(|block| match block {
            ContentBlock::Text { images, .. } => Some(images.clone()),
            _ => None,
        }),
        _ => None,
    });
    texts.collect()
}

/// A video it points to the same way is kept too, which a client reads a part at a time.
#[test]
fn an_image_a_reply_points_to_is_kept_as_it_was_when_the_reply_came() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    let worktree = PathBuf::from(workspace.path.clone().unwrap());
    let webm = protocol::fixtures::webm(2000);
    std::fs::write(worktree.join("shot.png"), png(96)).unwrap();
    std::fs::write(worktree.join("board.webm"), &webm).unwrap();
    client.session_prompt(&session.id, "say:![The shot](shot.png) ![The board](board.webm)", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    std::fs::write(worktree.join("shot.png"), png(128)).unwrap();

    client.session_prompt(&session.id, "say:![The shot](shot.png)", None).unwrap();

    let events = wait_for_turn_end(&client, &session.id, 2);
    let [first, second] = linked(&events).try_into().unwrap_or_else(|all| panic!("{all:?}"));
    let ([first, board], [second]) = (first.as_slice(), second.as_slice()) else { panic!("{first:?} {second:?}") };
    assert_eq!((first.address.as_str(), second.address.as_str()), ("shot.png", "shot.png"));
    assert_eq!(client.attachment_read(&session.id, &first.attachment.id).unwrap(), png(96), "as it was then");
    assert_eq!(client.attachment_read(&session.id, &second.attachment.id).unwrap(), png(128));
    assert_eq!((board.address.as_str(), board.attachment.media_type), ("board.webm", MediaType::Webm));
    let part = client.attachment_read_range(&session.id, &board.attachment.id, 1990, 64).unwrap();
    assert_eq!((part.data.as_slice(), part.file_bytes), (&webm[1990..], 2000), "a part, up to its end");
}

#[test]
fn an_image_a_tool_sends_back_is_kept_as_a_prompt_s_is_and_left_out_of_the_log() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    std::fs::write(PathBuf::from(workspace.path.unwrap()).join("shot.png"), png(300)).unwrap();

    client.session_prompt(&session.id, "read:shot.png", None).unwrap();

    wait_for_turn_end(&client, &session.id, 1);
    let (events, _) = client.session_read(&session.id, Seq::new(1), 100, true).unwrap();
    let result = events.iter().find_map(|e| match &e.body {
        EventBody::AgentUser { blocks, .. } => match blocks.as_slice() {
            [ContentBlock::CallResult { images, .. }] => Some((images.clone(), e.raw.clone().unwrap())),
            _ => None,
        },
        _ => None,
    });
    let Some((images, raw)) = result else { panic!("{events:?}") };
    let [image] = images.as_slice() else { panic!("{images:?}") };
    assert_eq!((image.media_type, image.size_bytes), (MediaType::Png, 300));
    assert_eq!(client.attachment_read(&session.id, &image.id).unwrap(), png(300));
    let bytes = AttachmentBytes::new(png(300)).to_base64();
    assert!(
        raw.contains(image.id.as_str()) && !raw.contains(&bytes),
        "the line names it rather than holding it: {raw}"
    );
}

#[test]
fn the_hub_keeps_an_outside_image_and_the_reason_another_was_skipped() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let folder = tempfile::tempdir().unwrap();
    let shot = folder.path().join("setting.png");
    let missing = folder.path().join("missing.png");
    std::fs::write(&shot, png(96)).unwrap();
    let say = format!("say:![Missing]({}) ![Setting]({})", missing.display(), shot.display());
    client.session_prompt(&session.id, &say, None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    std::fs::remove_file(&shot).unwrap();

    let (events, _) = client.session_read(&session.id, Seq::new(1), 100, false).unwrap();
    let images = linked(&events);
    let [saved] = images[0].as_slice() else { panic!("{images:?}") };
    assert_eq!(saved.address, shot.to_str().unwrap());
    assert_eq!(client.attachment_read(&session.id, &saved.attachment.id).unwrap(), png(96));
    let reason = events.iter().find_map(|event| {
        let EventBody::Assistant { blocks, .. } = &event.body else { return None };
        let ContentBlock::Text { skipped_images, .. } = &blocks[0] else { return None };
        skipped_images.first().map(|image| image.message.as_str())
    });
    assert_eq!(reason, Some("missing.png wasn't found"));
}
