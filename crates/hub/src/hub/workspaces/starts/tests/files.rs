//! The files a start carries wait on the hub, in the start's folder, until its prompt is queued, and then go with the
//! prompt to the new chat's agent, as a person's would.

use std::path::Path;
use std::sync::Arc;

use protocol::attachment::{Attachment, AttachmentBytes, MediaType, NewAttachment};
use protocol::capability::Control;
use protocol::event::EventBody;
use protocol::model::{AgentKind, AttachmentId, Follow, FollowEnd, Session, WorkspaceId};
use protocol::prompt::PromptFrom;
use protocol::worker::{StartWorkspace, WorkerRequest};

use super::starting::{asking, followed, given_a_prompt, left_ready, log, start, started_one, told, workspaces};
use crate::attachment_files::FileFor;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, a_chat, hub_with_stand_in_workers};
use crate::store::PendingStart;

pub(super) const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

pub(super) fn file(id: &str, name: &str, media_type: MediaType, data: &[u8]) -> NewAttachment {
    let size_bytes = u64::try_from(data.len()).unwrap();
    let attachment = Attachment { id: id.into(), name: name.into(), media_type, size_bytes };
    NewAttachment { attachment, data: AttachmentBytes::new(data.to_vec()) }
}

/// A screenshot and a log.
pub(super) fn shot_and_log() -> Vec<NewAttachment> {
    vec![file("a-shot", "error.png", MediaType::Png, PNG), file("a-log", "parser.log", MediaType::Text, b"panic\n")]
}

/// Asking for a prompt carrying `files`, keyed by the call `key`.
fn carrying(files: Vec<NewAttachment>, key: &str) -> StartWorkspace {
    StartWorkspace { attachments: files, ..asking("Fix the parser", key) }
}

/// The workspaces whose start has a folder of files on the hub `dir` has.
pub(super) fn start_folders(dir: &Path) -> Vec<String> {
    let Ok(folders) = std::fs::read_dir(dir.join("attachments/starts.files")) else { return Vec::new() };
    folders.map(|folder| folder.unwrap().file_name().to_string_lossy().into_owned()).collect()
}

/// Whether the hub has the bytes of `id` in `chat`'s folder.
pub(super) fn in_chats_folder(dir: &Path, chat: &Session, id: &str) -> bool {
    dir.join("attachments").join(chat.id.as_str()).join(id).exists()
}

/// As [`left_ready`], with the start carrying `files`, whose bytes are in its folder.
pub(super) async fn left_ready_carrying(hub: &Arc<Hub>, asking: &Session, files: Vec<NewAttachment>) -> Follow {
    let records = files.iter().map(|file| file.attachment.clone()).collect();
    let follow = left_ready(hub, asking, |start| PendingStart { files: records, ..start }).await;
    let kept_for = FileFor::Start(followed(&follow));
    for NewAttachment { attachment, data } in files {
        hub.attachment_files.write(&kept_for, &attachment.id, data.into_vec()).await.unwrap();
    }
    follow
}

/// The name and the bytes of each file the stand-in worker was asked to write into a worktree.
fn written(asked: &Asked) -> Vec<(String, Vec<u8>)> {
    let mut written = asked.requests(|request| {
        let WorkerRequest::AttachmentWrite(write) = request else { return None };
        Some((write.name.clone(), write.data.as_slice().to_vec()))
    });
    written.sort();
    written
}

/// The names of the files the prompt recorded in `chat` carries, with who it's from.
fn carried(hub: &Hub, chat: &Session) -> Vec<(Vec<String>, PromptFrom)> {
    let prompts = log(hub, &chat.id).into_iter().filter_map(|event| {
        let EventBody::UserPrompt { prompt, from, .. } = event.body else { return None };
        Some((prompt.files.into_iter().map(|file| file.name).collect(), from))
    });
    prompts.collect()
}

/// Where each file the agent was handed with a prompt was put.
fn handed(asked: &Asked) -> Vec<String> {
    asked
        .requests(|request| {
            let WorkerRequest::AgentControl(handed) = request else { return None };
            let Control::Prompt { prompt, .. } = &handed.control else { return None };
            Some(prompt.files.iter().map(|file| file.path.clone()).collect::<Vec<_>>())
        })
        .concat()
}

/// The issue's "done when", inside the hub.
#[tokio::test]
async fn a_starts_files_reach_its_chats_agent_with_its_prompt_and_the_hub_keeps_only_its_images() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;

    let answer = start(&hub, &chat, carrying(shot_and_log(), "toolu_1")).await.unwrap();
    let (started, _) = given_a_prompt(&hub, &asked, &started_one(&answer)).await;

    let from_the_chat = PromptFrom::Session { session: chat.id.clone() };
    assert_eq!(carried(&hub, &started), [(vec!["error.png".to_string(), "parser.log".to_string()], from_the_chat)]);
    assert_eq!(written(&asked), [("error.png".into(), PNG.to_vec()), ("parser.log".into(), b"panic\n".to_vec())]);
    let worktree = hub.workspace(&started.workspace_id).await.unwrap().path.unwrap();
    let attachments = format!("{worktree}/.context/attachments");
    assert_eq!(handed(&asked), [format!("{attachments}/error.png"), format!("{attachments}/parser.log")]);
    assert_eq!(start_folders(dir.path()), [] as [String; 0], "the start's folder goes once its prompt is queued");
    assert!(in_chats_folder(dir.path(), &started, "a-shot"), "the hub keeps the image to draw");
    assert!(!in_chats_folder(dir.path(), &started, "a-log"), "and lets go of the rest once it's sent");
}

/// Each with a hub's words, which only a worker of another build reaches, since this build's worker refuses each first.
#[tokio::test]
async fn a_start_with_a_file_a_prompt_cant_carry_is_refused_and_keeps_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let before = workspaces(&hub);
    let eleven = (0..11).map(|n| file(&format!("a-{n}"), "notes.txt", MediaType::Text, b"notes")).collect();
    let refusals = [
        (vec![file("a-1", "empty.log", MediaType::Text, b"")], "the file is empty"),
        (vec![file("a-1", "shot.png", MediaType::Png, b"notes")], "the file says it's image/png but it's text/plain"),
        (eleven, "a prompt can carry at most 10 files"),
        (
            vec![file("../a-1", "notes.txt", MediaType::Text, b"notes")],
            "an attachment's ID can only be lowercase letters, digits, - and _",
        ),
        (
            vec![file("a-1", "a.txt", MediaType::Text, b"a"), file("a-1", "b.txt", MediaType::Text, b"b")],
            "two files have the ID a-1",
        ),
    ];

    for (files, said) in refusals {
        assert_eq!(start(&hub, &chat, carrying(files, "toolu_1")).await.unwrap_err(), said);
    }

    assert_eq!(workspaces(&hub), before);
    assert_eq!(hub.store.follow_of_key(&chat.id, &"toolu_1".into()).unwrap(), None);
    assert!(!dir.path().join("attachments/starts.files").exists(), "no byte was written");
}

/// One after the other, as a worker asks a new hub again, and both at once, as two hubs can't but two connections can,
/// where the ask that loses the race lets go of the files it kept.
#[tokio::test]
async fn a_start_asked_twice_keeps_one_set_of_files() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let before = workspaces(&hub);

    let first = start(&hub, &chat, carrying(shot_and_log(), "toolu_1")).await.unwrap();
    let again = start(&hub, &chat, carrying(shot_and_log(), "toolu_1")).await.unwrap();
    let (one, other) = tokio::join!(
        start(&hub, &chat, carrying(shot_and_log(), "toolu_2")),
        start(&hub, &chat, carrying(shot_and_log(), "toolu_2"))
    );
    let (one, other) = (one.unwrap(), other.unwrap());
    let (first_chat, _) = given_a_prompt(&hub, &asked, &started_one(&first)).await;
    let (raced_chat, _) = given_a_prompt(&hub, &asked, &started_one(&one)).await;

    assert_eq!(workspaces(&hub), before + 2);
    assert_eq!((started_one(&again), started_one(&other)), (started_one(&first), started_one(&one)));
    for chat in [first_chat, raced_chat] {
        assert_eq!(carried(&hub, &chat)[0].0.len(), 2, "{}", chat.id);
    }
    assert_eq!(start_folders(dir.path()), [] as [String; 0]);
}

#[tokio::test]
async fn a_forwarded_start_finds_the_older_workers_start_even_if_the_files_are_gone() {
    use protocol::fixtures::mcp::{headers, offering_tasks};
    use protocol::worker::{AskReply, ForwardMcp, WorkerAsk};
    use serde_json::json;

    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let before = workspaces(&hub);
    let first = start(&hub, &chat, carrying(shot_and_log(), "toolu_1")).await.unwrap();
    let workspace = started_one(&first);
    let (given, _) = given_a_prompt(&hub, &asked, &workspace).await;
    let params =
        json!({"name":"start_workspace","arguments":{"prompt":"Fix the parser","files":["error.png","parser.log"]}});
    let retry = ForwardMcp {
        headers: headers("tools/call", Some("start_workspace")),
        body: String::from_utf8(offering_tasks("tools/call", &params)).unwrap(),
        key: "new-request".into(),
    };
    let offline = crate::worker_link::WorkerLink::unconnected();

    let reply = hub.answer_ask(&chat.workspace_id, &offline, chat.id, WorkerAsk::ForwardMcp(retry)).await.unwrap();

    let AskReply::Mcp(answer) = reply else { panic!("an MCP reply") };
    let record = &answer.body.unwrap()["result"]["structuredContent"];
    assert_eq!(record["workspace"], protocol::link::Link::Workspace(workspace).to_string());
    assert_eq!(record["follow"], protocol::link::Link::Follow(first.follow.id).to_string());
    assert_eq!(workspaces(&hub), before + 1);
    assert_eq!(carried(&hub, &given)[0].0.len(), 2);
}

/// As a hub that stopped once the workspace was ready leaves it.
#[tokio::test]
async fn a_hub_carries_on_a_start_with_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = followed(&left_ready_carrying(&hub, &chat, shot_and_log()).await);

    hub.clone().carry_on_starts().await;
    let (started, _) = given_a_prompt(&hub, &asked, &id).await;

    assert_eq!(carried(&hub, &started)[0].0, ["error.png", "parser.log"]);
    assert_eq!(written(&asked), [("error.png".into(), PNG.to_vec()), ("parser.log".into(), b"panic\n".to_vec())]);
    assert_eq!(start_folders(dir.path()), [] as [String; 0]);
}

/// As a hub that stopped after it gave the chat the files' bytes, and before the commit that queues the prompt, leaves
/// it.
#[tokio::test]
async fn a_hub_carries_on_a_start_whose_chat_it_gave_the_files_already() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let follow = left_ready_carrying(&hub, &chat, shot_and_log()).await;
    let given = its_chat(&hub, &follow).await;
    for NewAttachment { attachment, data } in shot_and_log() {
        hub.attachment_files.write(&FileFor::Session(given.id.clone()), &attachment.id, data.into_vec()).await.unwrap();
    }

    hub.clone().carry_on_starts().await;
    let (started, _) = given_a_prompt(&hub, &asked, &followed(&follow)).await;

    assert_eq!(started.id, given.id);
    assert_eq!(carried(&hub, &started)[0].0, ["error.png", "parser.log"]);
    assert_eq!(written(&asked), [("error.png".into(), PNG.to_vec()), ("parser.log".into(), b"panic\n".to_vec())]);
    assert_eq!(start_folders(dir.path()), [] as [String; 0]);
}

/// The chat of the start `follow` follows, made and kept as the start's, as the hub does once the workspace is ready.
pub(super) async fn its_chat(hub: &Arc<Hub>, follow: &Follow) -> Session {
    let workspace = followed(follow);
    let chat = hub.session_ensure(workspace.clone(), AgentKind::Claude).await.unwrap();
    hub.store.start_chat_made(&workspace, &follow.id, &chat.id).unwrap().expect("its start").session
}

#[tokio::test]
async fn a_start_whose_files_the_hub_no_longer_has_sends_nothing_and_ends_its_follow_naming_one() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let follow = left_ready_carrying(&hub, &chat, shot_and_log()).await;
    let id = followed(&follow);
    hub.attachment_files.remove(&FileFor::Start(id.clone()), &"a-log".into()).await.unwrap();

    hub.clone().carry_on_starts().await;
    let news = told(&hub, &asked, &chat.id).await;

    let said = format!(
        "Roundhouse made roundhouse://workspace/{id} but couldn't start its chat (the hub no longer has parser.log), \
         which ended roundhouse://follow/f-lisbon."
    );
    assert_eq!(news, [said]);
    assert_eq!(hub.store.follow(&follow.id).unwrap().ended.map(|ended| ended.how), Some(FollowEnd::PromptNotTaken));
    let made = hub.store.list_sessions(&id).unwrap();
    assert!(made.iter().all(|chat| chat.queued.is_empty() && asked.prompts_given(&chat.id).is_empty()));
    assert!(made.iter().all(|chat| !in_chats_folder(dir.path(), chat, "a-shot")), "what it was given goes");
    assert_eq!(start_folders(dir.path()), [] as [String; 0]);
}

/// As a hub that stopped before it removed a folder leaves it, or one whose workspace it left half made.
#[tokio::test]
async fn the_hub_removes_the_folder_of_each_start_that_has_gone_and_keeps_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let kept = followed(&left_ready_carrying(&hub, &chat, shot_and_log()).await);
    let gone = FileFor::Start(WorkspaceId::from("w-gone"));
    hub.attachment_files.write(&gone, &AttachmentId::from("a-log"), b"panic\n".to_vec()).await.unwrap();

    hub.tidy_start_files().await;

    assert_eq!(start_folders(dir.path()), [kept.to_string()]);
}
