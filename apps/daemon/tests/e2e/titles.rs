//! The hub's own tests, in its `hub/titles`, have where each title comes from, and when it stays.

#![cfg(test)]

use std::path::Path;

use client_core::Connection;
use protocol::attachment::{Attachment, MediaType};
use protocol::model::{AttachmentId, Session, TitleSource};
use protocol::prompt::Prompt;

use crate::support::{TIMEOUT, TestDaemon, is_alive, patient_with_workers, wait_until, workspace};

fn prompt_for_a_held_title(
    daemon: &TestDaemon,
    client: &Connection,
    chat: &Session,
    title: &str,
) -> std::path::PathBuf {
    let state = daemon.agent_state();
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("title"), title).unwrap();
    std::fs::write(state.join("title-held"), "").unwrap();
    client.session_prompt(&chat.id, "say:fix the login\nit loops", None).unwrap();
    wait_until("the call for a title", || state.join("title-pids").exists());
    state
}

/// An image is enough of a PNG for anything that only looks at how it starts, which is all the hub and the fake agent
/// do.
fn add(client: &Connection, chat: &Session, name: &str, media_type: MediaType) -> Attachment {
    let data = if media_type == MediaType::Png {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.resize(300, 7);
        png
    } else {
        b"error at line 42".to_vec()
    };
    let id = AttachmentId::from(name.replace('.', "-"));
    client.attachment_add(&chat.id, &id, name, media_type, data).unwrap()
}

fn given_with(state: &Path) -> String {
    std::fs::read_to_string(state.join("title-images")).unwrap()
}

fn ready_to_title(daemon: &TestDaemon) -> std::path::PathBuf {
    let state = daemon.agent_state();
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("title"), "Fix the queue error").unwrap();
    state
}

/// A prompt such as "how do we fix this?" can be about a screenshot, so the model is given its images, and only them.
#[test]
fn a_prompts_images_go_with_it_for_its_title() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (made, chat) = daemon.workspace(&client);
    let state = ready_to_title(&daemon);
    let carried =
        vec![add(&client, &chat, "shot.png", MediaType::Png).id, add(&client, &chat, "build.log", MediaType::Text).id];

    client.session_prompt_with(&chat.id, None, Prompt::carrying("say:how do we fix this?", carried)).unwrap();

    wait_until("the chat's generated title", || {
        client.session_get(&chat.id).unwrap().title_source == TitleSource::Generated
    });
    assert_eq!(workspace(&client, &made.id).title.as_deref(), Some("Fix the queue error"));
    assert_eq!(given_with(&state), "attached: image/png 300 bytes", "the image, and not the log");
    assert_eq!(std::fs::read_to_string(state.join("title-prompt")).unwrap(), "say:how do we fix this?");
}

/// A call stuck on a title would otherwise keep the worker running.
#[test]
fn archiving_stops_a_title_call_under_way_and_what_it_started() {
    let daemon = TestDaemon::start_with(vec![patient_with_workers().env()]);
    let client = daemon.client();
    let (made, chat) = daemon.workspace(&client);
    let state = prompt_for_a_held_title(&daemon, &client, &chat, "Fix the login redirect");
    let pids: Vec<u32> =
        std::fs::read_to_string(state.join("title-pids")).unwrap().split(' ').map(|pid| pid.parse().unwrap()).collect();

    let (paths, id, (archived, archiving)) = (daemon.paths(), made.id.clone(), std::sync::mpsc::channel());
    std::thread::spawn(move || {
        let answer = local_hub::connect_local(&paths, "test").unwrap().workspace_archive(&id, true);
        archived.send(answer.map(drop).map_err(|e| e.to_string()))
    });

    // Long before the hub would end a worker that a call kept running, which it gives ten minutes here.
    archiving.recv_timeout(TIMEOUT).expect("the archive to be answered").unwrap();
    for pid in pids {
        wait_until("the call to stop", || !is_alive(pid));
    }
    assert_eq!(workspace(&client, &made.id).title_source, TitleSource::FirstLine, "and its title stays");
}
