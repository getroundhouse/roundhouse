use protocol::attachment::{Attachment, AttachmentBytes, MediaType};
use protocol::capability::settings::Effort;
use protocol::client::ErrorCode;
use protocol::client::new_workspace::NewWorkspaceCreate;
use protocol::event::EventBody;
use protocol::model::{
    AgentDescription, AgentKind, AttachmentId, ChatId, ModelName, NewWorkspaceDraft, NewWorkspaceDraftToKeep,
    ProjectId, Seq, WorkspaceId,
};
use protocol::prompt::Prompt;
use protocol::provider::WorkerEnvironment;
use protocol::worker::PrepareWorkspace;

use crate::attachment_files::FileFor;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{TIMEOUT, hub_with_environment, hub_with_stand_in_workers};
use crate::hub::tests::{described, hub_in};
use crate::store::AddedBy;

pub(super) fn in_the_repo(files: &[&str]) -> NewWorkspaceDraftToKeep {
    NewWorkspaceDraftToKeep {
        project_id: Some(ProjectId::from("r")),
        repository_id: Some("repo-r".into()),
        text: "fix the login".to_string(),
        files: files.iter().map(|&id| id.into()).collect(),
        ..NewWorkspaceDraftToKeep::default()
    }
}

pub(super) fn creation(made_of: NewWorkspaceDraftToKeep, request: &str) -> NewWorkspaceCreate {
    NewWorkspaceCreate {
        made_of,
        client_request_id: request.into(),
        section: None,
        workspace_id: crate::hub::new_id().into(),
    }
}

async fn added_to_the_dialog(hub: &Hub, id: &str, name: &str, said: &[u8]) {
    let data = AttachmentBytes::new(said.to_vec());
    hub.file_add(FileFor::NewWorkspace, id.into(), name.into(), MediaType::Text, data, AddedBy::Client).await.unwrap();
}

/// Planning on Sonnet at low effort, which isn't how a chat nobody has chosen for runs.
pub(super) async fn kept_in_the_dialog(hub: &Hub) -> NewWorkspaceDraftToKeep {
    added_to_the_dialog(hub, "notes", "notes.txt", b"one\n").await;
    let draft = NewWorkspaceDraftToKeep {
        model: Some(ModelName::named("sonnet")),
        effort: Some(Effort::Low),
        mode: Some(protocol::fixtures::plan_mode()),
        ..in_the_repo(&["notes"])
    };
    hub.new_workspace_draft_keep(draft.clone()).await.unwrap();
    draft
}

fn first_open(hub: &Hub, workspace: &WorkspaceId) -> crate::store::Chat {
    hub.store.open_chat(workspace, |_| true).unwrap().unwrap()
}

pub(super) fn prompts(hub: &Hub, chat: &ChatId) -> Vec<Prompt<Attachment>> {
    let events = hub.store.read_events(chat, Seq::FIRST, 100, u64::MAX, false).unwrap();
    let prompt = |body| if let EventBody::UserPrompt { prompt, .. } = body { Some(prompt) } else { None };
    events.into_iter().filter_map(|event| prompt(event.body)).collect()
}

pub(super) async fn in_the_dialog(hub: &Hub) -> NewWorkspaceDraft {
    hub.records_list().await.unwrap().new_workspace_draft.unwrap()
}

async fn dialogs_file(hub: &Hub, id: &str) -> Result<Vec<u8>, ErrorCode> {
    hub.file_read(FileFor::NewWorkspace, id.into()).await.map(AttachmentBytes::into_vec).map_err(|e| e.code)
}

/// The dialog goes on naming the provider for the next workspace.
#[tokio::test]
async fn a_workspace_made_from_the_dialog_runs_on_the_provider_it_names() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    asked.offer_second(&hub);
    let address = protocol::model::RepoUrl::try_from("https://example.invalid/org/repo.git".to_owned()).unwrap();
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&address)).unwrap();
    let made_of =
        NewWorkspaceDraftToKeep { agent: Some(AgentKind::Claude), provider: Some("second".into()), ..in_the_repo(&[]) };
    hub.new_workspace_draft_keep(made_of.clone()).await.unwrap();

    let made = hub.new_workspace_create("desktop".into(), creation(made_of, "make it")).await.unwrap();

    assert_eq!(made.workspace.provider.as_str(), "second");
    let kept = in_the_dialog(&hub).await;
    assert_eq!((kept.text.as_str(), kept.provider), ("", Some("second".into())));
}

/// The workspace's agent starts only once the worker has put the prompt's file in the worktree.
#[tokio::test]
async fn a_workspace_made_from_the_dialog_has_what_it_said_and_the_dialog_is_emptied() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let made_of = kept_in_the_dialog(&hub).await;

    let made = hub.new_workspace_create("desktop".into(), creation(made_of.clone(), "make it")).await.unwrap();

    let workspace = &made.workspace;
    let chat = hub.store.chat(&made.first_chat).unwrap();
    let (selection, approval) = hub.store.chat_settings(&chat.id).unwrap();
    assert_eq!((made.unchosen, made.unsent), (None, None));
    assert_eq!((&chat.workspace_id, &workspace.project_id), (&workspace.id, made_of.project_id.as_ref().unwrap()));
    assert_eq!(
        (&selection.model, selection.effort.clone(), approval),
        (&ModelName::named("sonnet"), Effort::Low, protocol::fixtures::plan_mode())
    );
    assert_eq!(hub.store.composer(&chat.id).selection, selection);
    let [Prompt { text, files, .. }] = prompts(&hub, &chat.id).try_into().unwrap();
    assert_eq!(text, "fix the login");
    assert_eq!(
        files.iter().map(|file| (file.id.as_str(), file.name.as_str())).collect::<Vec<_>>(),
        [("notes", "notes.txt")]
    );
    let kept = in_the_dialog(&hub).await;
    assert_eq!((kept.text.as_str(), kept.files.as_slice(), kept.mode), ("", [].as_slice(), None));
    assert_eq!(
        (kept.project_id, kept.repository_id, kept.model, kept.effort),
        (made_of.project_id, made_of.repository_id, None, None),
        "the next workspace starts from the current preferences"
    );
    assert_eq!(dialogs_file(&hub, "notes").await, Err(ErrorCode::NotFound), "the dialog's copy is let go of");
    let worktree = workspace.path.clone().unwrap();
    let notes = format!("{worktree}/.context/attachments/notes.txt");
    assert_eq!(asked.files_given(&chat.id).await, [(notes, b"one\n".to_vec())]);
    assert_eq!(asked.launches(&chat.id)[0].cwd, worktree);
}

#[tokio::test]
async fn whats_typed_in_the_dialog_since_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    let made_of = kept_in_the_dialog(&hub).await;
    let since = NewWorkspaceDraftToKeep { text: "fix the logout".to_string(), ..made_of.clone() };
    hub.new_workspace_draft_keep(since).await.unwrap();

    let made = hub.new_workspace_create("desktop".into(), creation(made_of, "make it")).await.unwrap();

    assert_eq!(prompts(&hub, &made.first_chat)[0].text, "fix the login");
    assert_eq!(in_the_dialog(&hub).await.text, "fix the logout");
    assert_eq!(dialogs_file(&hub, "notes").await.as_deref(), Ok(b"one\n".as_slice()), "it still names its file");
}

#[tokio::test]
async fn sent_again_it_makes_nothing_more() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let made_of = kept_in_the_dialog(&hub).await;
    let before = hub.workspace_list(true).await.unwrap().len();
    let request = creation(made_of, "make it");
    let first = hub.new_workspace_create("desktop".into(), request.clone()).await.unwrap();

    let chat = first_open(&hub, &first.workspace.id);
    let again = hub.new_workspace_create("phone".into(), request).await.unwrap();

    assert_eq!(again.workspace.id, first.workspace.id);
    assert_eq!(again.first_chat, chat.id);
    assert_eq!(again.unsent, None);
    let prompt = hub.store.scheduled_prompt(&chat.id, &"make it".into()).unwrap();
    assert_eq!(hub.store.prompt_device(&chat.id, prompt.logged.unwrap()).unwrap(), Some("desktop".into()));
    assert_eq!(prompts(&hub, &chat.id).len(), 1);
    assert_eq!(hub.workspace_list(true).await.unwrap().len(), before + 1);
    assert_eq!(asked.requests::<PrepareWorkspace>().len(), 1, "its worker was asked for one worktree");
}

#[tokio::test]
async fn with_nothing_typed_the_workspace_and_its_chat_are_made_and_nothing_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    let made_of = NewWorkspaceDraftToKeep { text: String::new(), files: Vec::new(), ..kept_in_the_dialog(&hub).await };
    hub.new_workspace_draft_keep(made_of.clone()).await.unwrap();

    let request = creation(made_of, "make it");
    let id = request.workspace_id.clone();

    let made = hub.new_workspace_create("desktop".into(), request).await.unwrap();

    assert_eq!(made.workspace.id, id);
    let chat = first_open(&hub, &id);
    assert_eq!(chat.id, made.first_chat);
    assert_eq!(hub.store.chat_settings(&chat.id).unwrap().1, protocol::fixtures::plan_mode());
    assert_eq!(made.unsent, None);
    assert_eq!(prompts(&hub, &made.first_chat), []);
    assert_eq!(in_the_dialog(&hub).await.mode, None, "the dialog is emptied, plan mode too");
}

/// The effort picked is one Claude doesn't offer, as this hub describes it.
#[tokio::test]
async fn a_prompt_for_a_chat_that_couldnt_be_given_what_was_picked_goes_to_its_composer_with_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    let made_of = NewWorkspaceDraftToKeep { effort: Some(Effort::Max), ..kept_in_the_dialog(&hub).await };
    hub.new_workspace_draft_keep(made_of.clone()).await.unwrap();

    let made = hub.new_workspace_create("desktop".into(), creation(made_of, "make it")).await.unwrap();

    let unchosen = made.unchosen.map(|unchosen| unchosen.code);
    assert_eq!(unchosen, Some(ErrorCode::InvalidRequest), "it says the chat couldn't be given what was picked");
    let unsent = made.unsent.map(|unsent| (unsent.error.code, unsent.in_composer));
    assert_eq!(unsent, Some((ErrorCode::InvalidRequest, true)));
    let draft = hub.store.draft(&made.first_chat);
    assert_eq!(hub.store.chat_settings(&made.first_chat).unwrap().1, protocol::fixtures::plan_mode());
    assert_eq!(draft.text, "fix the login");
    assert_eq!(draft.files.iter().map(|file| file.id.as_str()).collect::<Vec<_>>(), ["notes"]);
    assert_eq!(prompts(&hub, &made.first_chat), []);
    assert_eq!(in_the_dialog(&hub).await.text, "", "the chat has it now");
}

/// The hub has lost the file's bytes, so it can't be copied.
#[tokio::test]
async fn a_prompt_whose_file_cant_be_copied_stays_in_the_dialog_with_every_file() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    added_to_the_dialog(&hub, "lost", "lost.txt", b"two\n").await;
    let made_of =
        NewWorkspaceDraftToKeep { files: vec!["notes".into(), "lost".into()], ..kept_in_the_dialog(&hub).await };
    hub.new_workspace_draft_keep(made_of.clone()).await.unwrap();
    std::fs::remove_file(dir.path().join("attachments").join("workspace-draft.files").join("lost")).unwrap();

    let made = hub.new_workspace_create("desktop".into(), creation(made_of, "make it")).await.unwrap();

    let unsent = made.unsent.map(|unsent| (unsent.error.code, unsent.in_composer));
    assert_eq!(unsent, Some((ErrorCode::NotFound, false)));
    assert!(hub.store.draft(&made.first_chat).is_empty(), "nothing went to the composer");
    assert_eq!(prompts(&hub, &made.first_chat), []);
    let kept = in_the_dialog(&hub).await;
    assert_eq!(kept.text, "fix the login", "the dialog still has it");
    assert_eq!(kept.files.iter().map(|file| file.id.as_str()).collect::<Vec<_>>(), ["notes", "lost"]);
    assert_eq!(dialogs_file(&hub, "notes").await.as_deref(), Ok(b"one\n".as_slice()));
}

#[tokio::test]
async fn what_cant_be_made_is_refused_before_anything_is() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let before = hub.workspace_list(true).await.unwrap();
    let nowhere = NewWorkspaceDraftToKeep { project_id: None, ..in_the_repo(&[]) };
    let too_many: Vec<String> = (0..=protocol::attachment::MAX_PER_PROMPT).map(|n| format!("f{n}")).collect();
    let too_many = in_the_repo(&too_many.iter().map(String::as_str).collect::<Vec<_>>());
    let refusals = [
        (nowhere, ErrorCode::InvalidRequest),
        (too_many, ErrorCode::InvalidRequest),
        (in_the_repo(&["not-the-dialogs"]), ErrorCode::NotFound),
    ];

    for (n, (made_of, code)) in refusals.into_iter().enumerate() {
        let refused = hub.new_workspace_create("desktop".into(), creation(made_of, &format!("make {n}"))).await;

        assert_eq!(refused.map_err(|e| e.code).err(), Some(code), "the request {n}");
    }
    assert_eq!(hub.workspace_list(true).await.unwrap(), before, "no workspace was made");
}

/// Making the workspace fails here, since this hub never starts a worker, and the file waits all the same.
#[tokio::test]
async fn the_dialogs_files_wait_as_long_again_once_a_workspace_is_made_from_them() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    added_to_the_dialog(&hub, "f1", "notes.txt", b"a line\n").await;
    // Added at the start of the clock, so long before it's asked for, by any clock.
    hub.store.holding_writes().execute("UPDATE new_workspace_draft_files SET created_at_ms = 0", []).unwrap();

    let _ = hub.new_workspace_create("desktop".into(), creation(in_the_repo(&["f1"]), "make")).await;

    let let_go_of = hub.blocking(|store| store.let_go_of_unnamed_new_workspace_draft_files(1)).await;
    assert_eq!(let_go_of.unwrap(), Vec::<AttachmentId>::new(), "added before it was asked for, and renewed since");
}

#[tokio::test]
async fn a_first_chat_asked_for_as_the_workspace_is_made_is_the_one_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let other = AgentDescription { kind: AgentKind::Codex, name: "Codex".to_string(), ..described() };
    let (hub, _asked) = hub_with_environment(dir.path(), WorkerEnvironment::HUB_MACHINE, vec![described(), other]);
    let workspace = hub.make_workspace("r".into(), None, None, None, None, Some(AgentKind::Codex)).await.unwrap();

    let asked_for = hub.ensure_open_chat(workspace.id.clone(), AgentKind::Claude, |_| true).await.unwrap();

    assert_eq!(hub.store.chat_selection(&asked_for).unwrap().agent, AgentKind::Codex);
    let made_of = NewWorkspaceDraftToKeep { agent: Some(AgentKind::Codex), ..in_the_repo(&[]) };
    let (first, _, unchosen) = hub.first_chat(&workspace.id, &made_of).await.unwrap();
    assert_eq!((first, unchosen), (asked_for, None), "the hub's first chat is the one asked for");
    let next = hub.make_workspace("r".into(), None, None, None, None, None).await.unwrap();
    let anyones = hub.ensure_open_chat(next.id, AgentKind::Claude, |_| true).await.unwrap();
    assert_eq!(
        hub.store.chat_selection(&anyones).unwrap().agent,
        AgentKind::Claude,
        "a workspace made otherwise runs what's asked for"
    );
}

#[tokio::test]
async fn a_missing_starting_level_preserves_the_draft_until_the_person_chooses() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let draft = in_the_repo(&[]);
    hub.new_workspace_draft_keep(draft.clone()).await.unwrap();
    let before = hub.workspace_list(true).await.unwrap();
    let refused = hub.new_workspace_create("desktop".into(), creation(draft.clone(), "make")).await;
    assert_eq!(refused.unwrap_err().code, ErrorCode::Unavailable);
    assert_eq!(hub.workspace_list(true).await.unwrap(), before);
    assert_eq!(in_the_dialog(&hub).await.text, draft.text);
}

#[tokio::test]
async fn a_captured_preview_outlives_a_change_of_starting_level() {
    use protocol::client::agent_catalog::AgentCatalogClient;
    use protocol::model_scale::ScaleLevelId;
    use protocol::prompt::SelectionOrigin;

    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    let client = AgentCatalogClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let mut watch = client.current().watch().await.unwrap();
    let mut prefs = watch.initial.preferences.clone().unwrap();
    let level_id = ScaleLevelId(1);
    prefs.start_level_id = level_id;
    let changed = client.save_preferences(prefs).await.unwrap();
    let _update = tokio::time::timeout(TIMEOUT, watch.next()).await.unwrap().unwrap();
    let preview = client.current().snapshot().await.unwrap();
    assert_eq!(preview.preferences.as_ref(), Some(&changed));
    let choice = preview.resolve_level(level_id, &"local".into(), None, |_| true).unwrap();
    let draft = NewWorkspaceDraftToKeep {
        agent: Some(choice.agent),
        model: Some(choice.model.clone()),
        effort: Some(choice.effort.clone()),
        speed: Some(choice.speed.clone()),
        level_id: Some(level_id),
        ..in_the_repo(&[])
    };
    hub.new_workspace_draft_keep(draft.clone()).await.unwrap();
    let mut next = changed;
    next.start_level_id = ScaleLevelId(4);
    client.save_preferences(next).await.unwrap();
    let made = hub.new_workspace_create("desktop".into(), creation(draft, "start")).await.unwrap();
    assert_eq!(made.unchosen, None);
    let composer = hub.store.composer(&made.first_chat);
    assert_eq!(composer.selection, choice);
    assert_eq!(composer.origin, SelectionOrigin::Level(level_id));
    assert_eq!(prompts(&hub, &made.first_chat)[0].selection.as_deref(), Some(&choice));
    let kept = in_the_dialog(&hub).await;
    assert_eq!((kept.agent, kept.model, kept.effort, kept.speed, kept.level_id), (None, None, None, None, None));
}

#[tokio::test]
async fn a_fresh_dialog_uses_the_first_available_choice_and_retries_keep_it() {
    use protocol::model_scale::ScaleLevelId;

    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    let mut prefs = hub.store.model_preferences().unwrap();
    prefs.start_level_id = ScaleLevelId(1);
    let mut saved = hub.store.save_model_preferences(prefs, None, || Ok(())).unwrap().unwrap();
    let request = creation(in_the_repo(&[]), "make");
    let first = hub.new_workspace_create("desktop".into(), request.clone()).await.unwrap();
    let chat = first_open(&hub, &first.workspace.id);
    let selection = hub.store.chat_selection(&chat.id).unwrap();
    assert_eq!(selection.model.as_str(), "sonnet");
    assert_eq!(selection.effort, Effort::Medium);
    saved.start_level_id = ScaleLevelId(4);
    hub.store.save_model_preferences(saved, None, || Ok(())).unwrap();
    let retry = hub.new_workspace_create("desktop".into(), request).await.unwrap();
    assert_eq!(chat.id, retry.first_chat);
    assert_eq!(prompts(&hub, &chat.id).len(), 1);
}
