use client_core::{Connection, FileToSend, FilesFor};
use gpui_kit::{AppContext as _, ClipboardEntry, ClipboardItem, ExternalPaths, TestAppContext};
use protocol::attachment::MediaType;
use protocol::capability::settings::Effort;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::fixtures::plan_mode;
use protocol::model::{ModelName, NewWorkspaceDraft, NewWorkspaceDraftToKeep, Seq};
use protocol::prompt::Prompt;
use protocol::worker::{PrepareWorkspace, RestoreWorkspace};
use test_hub::{TestHub, WorkerAnswer};

use super::open_with_a_repo;
use crate::support::{Ui, wait_until};

fn kept(client: &Connection) -> NewWorkspaceDraft {
    client.records().unwrap().new_workspace_draft.unwrap()
}

fn typed_elsewhere(text: &str) -> NewWorkspaceDraftToKeep {
    NewWorkspaceDraftToKeep { text: text.to_string(), ..NewWorkspaceDraftToKeep::default() }
}

fn open_with_models(ui: &mut Ui<'_>) {
    ui.open_new_workspace();
    // The picker button appears while the catalog is loading. Its levels need the catalog.
    ui.wait("the model levels", |ui| ui.has(("model-level", 4usize)));
}

fn chosen(ui: &Ui<'_>) -> (ModelName, Effort) {
    ui.cx.read_entity(&ui.dialog(), |d, _| d.chosen()).expect("the hub describes the agent the first chat runs")
}

fn fail_workspace_creation(hub: &TestHub) {
    hub.on_worker_request(|_: &PrepareWorkspace| {
        Some(WorkerAnswer::Now(Err(ApiError::new(ErrorCode::Worker, "repository is gone"))))
    });
}

fn report_effort_and_files(hub: &TestHub) {
    hub.on_prompt(|mut turn| async move {
        let effort = turn.settings().effort.and_then(|e| e.as_str().map(str::to_string)).unwrap_or_default();
        let files: Vec<_> = turn
            .prompt
            .files
            .iter()
            .filter(|f| turn.attachment_bytes(&f.path).is_some())
            .map(|f| f.attachment.name.as_str())
            .collect();
        turn.say(format!("effort={effort}; files={}", files.join(",")));
    });
}

fn assert_first_chat_kept_choices(ui: &mut Ui<'_>, hub: &TestHub, client: &Connection, picked: &(ModelName, Effort)) {
    ui.wait("the first prompt, with the file read back", |ui| {
        let carried = ui.events().into_iter().find_map(|e| match e.body {
            EventBody::UserPrompt { prompt: Prompt { files: attachments, .. }, .. } => Some(attachments),
            _ => None,
        });
        carried.is_some_and(|files| files.iter().map(|file| file.name.as_str()).eq(["notes.txt"]))
    });
    ui.wait_idle_with("the agent to say its effort and the file", |text| {
        text.contains("effort=high") && text.contains("notes.txt")
    });
    let chat = test_hub::listed_chat(client, &ui.active_chat());
    assert_eq!((chat.agent.selection.model, chat.agent.selection.effort), *picked, "the first chat's model and effort");
    assert_eq!(ui.chat_mode(), Some(plan_mode()), "the first chat plans");
    // The transcript keeps the launch mode. Only the recorded event also names the model.
    let launched = hub.events_from(&chat.id, Seq::FIRST).into_iter().find_map(|e| match e.body {
        EventBody::AgentInit { model, mode, .. } => Some((model, mode)),
        _ => None,
    });
    assert_eq!(launched, Some((Some("sonnet".to_string()), Some(plan_mode()))), "the agent ran with them");
}

/// How the hub empties what it keeps is the hub's rule, which its tests in `new_workspace` pin.
#[gpui_kit::test]
fn whats_in_the_dialog_is_there_when_the_app_opens_again_and_is_the_first_chats(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_with_a_repo(cx);
    report_effort_and_files(&hub);
    let client = hub.connect("test").unwrap();
    let files = tempfile::tempdir().unwrap();
    let notes = files.path().join("notes.txt");
    std::fs::write(&notes, "the first line\n").unwrap();
    open_with_models(&mut ui);
    let starting = (ModelName::named("opus"), Effort::High);
    ui.wait("level 4 with only Claude available", |ui| chosen(ui) == starting);
    ui.paste(ClipboardItem::from(ClipboardEntry::ExternalPaths(ExternalPaths(vec![notes].into()))));
    ui.wait("the file to be attached", |ui| ui.dialog_attached() == ["notes.txt"]);
    ui.paste_text("effort; attached");
    ui.choose_model("new-workspace-model", "Sonnet high");
    ui.press("shift-tab");
    ui.press("escape");
    ui.wait("the hub to keep it", |_| {
        let kept = kept(&client);
        kept.text == "effort; attached" && kept.files.len() == 1 && kept.mode == Some(plan_mode())
    });

    ui.open_again_on();

    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    open_with_models(&mut ui);
    ui.wait("the file it kept", |ui| ui.dialog_attached() == ["notes.txt"]);
    assert_eq!(ui.dialog_text(), "effort; attached");
    assert!(ui.dialog_planning());
    let picked = (ModelName::named("sonnet"), Effort::High);
    assert_eq!(chosen(&ui), picked, "the model and effort it kept");
    let before = ui.view().records().workspaces().len();
    let making = hub.hold_worker().of::<PrepareWorkspace>().of::<RestoreWorkspace>();
    ui.press("enter");
    ui.wait("it to start making it", |_| making.runs() == 1);
    assert!(!ui.has_dialog());
    assert!(!ui.has("new-workspace-empty"), "there is no second create action during Lift");
    making.release();
    ui.wait_for_a_new_workspace(before);
    assert_first_chat_kept_choices(&mut ui, &hub, &client, &picked);
    ui.wait("making it to empty what the hub keeps", |_| {
        let kept = kept(&client);
        kept.text.is_empty() && kept.files.is_empty() && kept.mode.is_none()
    });
    ui.open_new_workspace();
    assert!(ui.dialog_attached().is_empty(), "creating takes what was attached");
    ui.wait("the next workspace returns to level 4", |ui| chosen(ui) == starting);
    assert!(!ui.dialog_planning(), "and with full access");
    assert!(!ui.shows_label("new-workspace", "Plan mode"));
}

#[gpui_kit::test]
fn a_change_made_to_the_dialog_elsewhere_shows_in_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    hub.project("signals");
    let elsewhere = hub.connect("elsewhere").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    ui.open_new_workspace();
    ui.input("typed here");
    ui.view().drafts().flushed().recv().unwrap();
    let notes = FileToSend::checked("notes.txt", MediaType::Text, b"a line\n".to_vec()).unwrap();
    let file = notes.attachment.id.clone();
    elsewhere.new_workspace_draft_file_add(&file, "notes.txt", MediaType::Text, notes.data).unwrap();
    let changed = NewWorkspaceDraftToKeep {
        text: "typed elsewhere".to_string(),
        files: vec![file],
        model: Some(ModelName::named("sonnet")),
        effort: Some(Effort::High),
        mode: Some(plan_mode()),
        ..NewWorkspaceDraftToKeep::default()
    };

    elsewhere.new_workspace_draft_keep(&changed).unwrap();

    ui.wait("what was typed elsewhere", |ui| ui.dialog_text() == "typed elsewhere");
    ui.wait("the file attached elsewhere", |ui| ui.dialog_attached() == ["notes.txt"]);
    assert!(ui.dialog_planning());
    assert_eq!(chosen(&ui), (ModelName::named("sonnet"), Effort::High));
    elsewhere.new_workspace_draft_keep(&NewWorkspaceDraftToKeep::default()).unwrap();
    ui.wait("the dialog to empty", |ui| ui.dialog_text().is_empty() && ui.dialog_attached().is_empty());
    assert_eq!(ui.cx.read_entity(&ui.dialog(), |d, _| d.mode()), None);
}

/// The change shows even though nothing on the record changes again to say so.
#[gpui_kit::test]
fn a_change_made_to_the_dialog_elsewhere_while_something_from_here_is_on_its_way_shows_once_its_arrived(
    cx: &mut TestAppContext,
) {
    let (hub, mut ui) = open_with_a_repo(cx);
    let elsewhere = hub.connect("elsewhere").unwrap();
    ui.open_new_workspace();
    ui.input("typed here");
    let drafts = ui.view().drafts();
    drafts.flushed().recv().unwrap();
    elsewhere.new_workspace_draft_keep(&typed_elsewhere("typed elsewhere")).unwrap();
    // Arrived in client-core, but nothing has run on the main thread since, so the dialog hasn't seen it.
    let records = ui.view().feed().unwrap();
    let in_records = || records.snapshot().new_workspace_draft().map_or_default(|draft| draft.text.clone());
    wait_until("client-core to hear of the change", || in_records() == "typed elsewhere");

    hub.wire().held_replies.hold();
    let file = FileToSend::checked("notes.txt", MediaType::Text, b"a line".to_vec()).unwrap();
    drafts.attach(FilesFor::NewWorkspace, file);
    let heard = |ui: &Ui<'_>| ui.cx.read_entity(&ui.dialog(), |d, _| d.kept().text.clone());
    ui.wait("the dialog to hear of it", |ui| heard(ui) == "typed elsewhere");
    assert_eq!(ui.dialog_text(), "typed here", "held back while the file is on its way");
    hub.wire().held_replies.let_go();

    ui.wait("what was typed elsewhere", |ui| ui.dialog_text() == "typed elsewhere");
}

/// A read is a task, and a test's tasks run only once it lets them, so what the test does next comes before the read.
fn kept_elsewhere_with_a_file(ui: &mut Ui<'_>, elsewhere: &Connection, typed: &str) {
    ui.open_new_workspace();
    ui.view().drafts().flushed().recv().unwrap();
    let notes = FileToSend::checked("notes.txt", MediaType::Text, b"a line\n".to_vec()).unwrap();
    let file = notes.attachment.id.clone();
    elsewhere.new_workspace_draft_file_add(&file, "notes.txt", MediaType::Text, notes.data).unwrap();
    elsewhere
        .new_workspace_draft_keep(&NewWorkspaceDraftToKeep { files: vec![file], ..typed_elsewhere(typed) })
        .unwrap();
    let records = ui.view().feed().unwrap();
    let in_records = || records.snapshot().new_workspace_draft().filter(|draft| draft.text == typed).cloned();
    wait_until("client-core to hear of the change", || in_records().is_some());
    let (dialog, record) = (ui.dialog(), in_records().unwrap());
    ui.cx
        .update_window(ui.handle, |_, window, cx| dialog.update(cx, |d, cx| d.take_kept_now(record, window, cx)))
        .unwrap();
}

/// The hub makes the workspace from what it keeps, and sends the files itself.
#[gpui_kit::test]
fn files_the_hub_kept_go_with_the_prompt_unread_or_come_back_if_the_workspace_cant_be_made(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_with_a_repo(cx);
    let client = hub.connect("test").unwrap();
    kept_elsewhere_with_a_file(&mut ui, &client, "say:with notes");
    let before = ui.view().records().workspaces().len();

    ui.press("enter");

    assert!(!ui.has_dialog(), "Create didn't wait");
    ui.wait_for_a_new_workspace(before);
    let carried = |ui: &Ui<'_>| {
        let prompt = ui.events().into_iter().find_map(|e| match e.body {
            EventBody::UserPrompt { prompt: Prompt { files: attachments, .. }, .. } => Some(attachments),
            _ => None,
        });
        prompt.map(|files| files.into_iter().map(|file| file.name).collect::<Vec<_>>())
    };
    ui.wait("the prompt", |ui| carried(ui).is_some());
    assert_eq!(carried(&ui), Some(vec!["notes.txt".to_string()]));
    ui.wait("the dialog emptied on the hub", |_| kept(&client).text.is_empty() && kept(&client).files.is_empty());
    assert!(ui.attached().is_empty(), "the file wasn't brought back once it had gone");

    // Typed differently, so what the app heard before of the first can't stand in for it.
    kept_elsewhere_with_a_file(&mut ui, &client, "say:with more notes");
    fail_workspace_creation(&hub);

    ui.press("enter");

    ui.wait("the workspace that can't be made to fail", |ui| ui.has("retry-create") && ui.is_free());
    // The hub's record of the workspace it began goes once making it fails, which the feed tells the app of apart from
    // the failure's reply.
    ui.wait("nothing more made", |ui| ui.view().records().workspaces().len() == before + 1);
    assert_eq!(ui.dialog_text(), "say:with more notes");
    ui.wait("the file read back", |ui| ui.dialog_attached() == ["notes.txt"]);
    assert_eq!(kept(&client).files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["notes.txt"]);
}

#[gpui_kit::test]
fn a_workspace_that_cant_be_made_gives_the_prompt_back_to_the_dialog_and_the_hub_keeps_it(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_with_a_repo(cx);
    let client = hub.connect("test").unwrap();
    fail_workspace_creation(&hub);

    open_with_models(&mut ui);
    ui.choose_model("new-workspace-model", "Sonnet");
    let picked = chosen(&ui);
    ui.press("shift-tab");
    ui.paste_text("say:never sent");
    ui.press("enter");

    ui.wait("the inline failure", |ui| ui.has("retry-create") && ui.is_free());
    assert!(ui.view().latest_error().is_none());
    ui.wait("no workspace", |ui| ui.view().records().workspaces().is_empty());
    assert!(ui.has("new-workspace-writing"), "the original draft is in the pane");
    assert_eq!(ui.dialog_text(), "say:never sent");
    assert_eq!(chosen(&ui), picked);
    assert!(ui.dialog_planning(), "plan mode comes back with the prompt");
    ui.wait("the hub to keep it again", |_| {
        let kept = kept(&client);
        kept.text == "say:never sent" && kept.mode == Some(plan_mode()) && kept.model.as_ref() == Some(&picked.0)
    });
}

#[gpui_kit::test]
fn a_retry_never_sends_the_follow_up_with_the_first_prompt(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_with_a_repo(cx);
    fail_workspace_creation(&hub);
    open_with_models(&mut ui);
    ui.input("first task");
    hub.wire().held_replies.hold();
    ui.press("enter");
    ui.input("next draft");
    hub.wire().held_replies.let_go();
    ui.wait("the first prompt to return", |ui| ui.has("retry-create") && ui.is_free());
    assert_eq!(ui.dialog_text(), "first task");
    hub.on_worker_request(|_: &PrepareWorkspace| None);
    ui.click("retry-create");
    ui.wait_for_a_new_workspace(0);
    assert_eq!(ui.composer_text(), "next draft");
}

#[gpui_kit::test]
fn a_failed_creation_keeps_the_model_picked_for_the_next_draft(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_with_a_repo(cx);
    fail_workspace_creation(&hub);
    open_with_models(&mut ui);
    let starting = chosen(&ui);
    ui.choose_model("new-workspace-model", "Sonnet");
    ui.paste_text("first request");
    hub.wire().held_replies.hold();
    ui.press("enter");
    ui.cx.update(|cx| cx.dispatch_action(&desktop::NewWorkspace));
    ui.wait("the new workspace pane", |ui| ui.has("new-workspace-writing"));
    assert_eq!(chosen(&ui), starting);
    ui.choose_model("new-workspace-model", "Opus");
    let next = chosen(&ui);
    ui.paste_text("second request");
    hub.wire().held_replies.let_go();
    ui.wait("both drafts after the failure", |ui| {
        let text = ui.dialog_text();
        text.contains("first request") && text.contains("second request")
    });
    assert_eq!(chosen(&ui), next);
}

#[gpui_kit::test]
fn the_model_shortcuts_and_settings_leave_the_workspace_draft_in_place(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_with_a_repo(cx);
    open_with_models(&mut ui);
    ui.input("Check");
    ui.press("alt-secondary-left");
    assert_eq!(chosen(&ui), (ModelName::named("opus"), Effort::Medium));
    ui.press("alt-secondary-right");
    assert_eq!(chosen(&ui), (ModelName::named("opus"), Effort::High));
    ui.press("secondary-1");
    ui.press("alt-secondary-left");
    assert_eq!(chosen(&ui), (ModelName::named("sonnet"), Effort::Medium));
    ui.press(if cfg!(target_os = "macos") { "secondary-escape" } else { "secondary-0" });
    assert_eq!(chosen(&ui), (ModelName::named("opus"), Effort::High));
    assert_eq!(ui.dialog_text(), "Check");
    ui.press("secondary-j");
    ui.input("medium opus");
    ui.press("enter");
    assert_eq!(chosen(&ui), (ModelName::named("opus"), Effort::Medium));
    ui.input(" these changes");
    assert_eq!(ui.dialog_text(), "Check these changes");
    ui.click("new-workspace-model");
    ui.click("manage-models");
    ui.wait("Models in Settings", |ui| ui.has("model-start"));
    ui.click("model-start");
    assert_eq!(ui.label(("start-at-level", 3usize)).as_deref(), Some("Level 4, Opus High"));
    ui.click(("start-at-level", 0usize));
    ui.wait("the saved starting level", |ui| ui.label("model-start").as_deref() == Some("New workspaces, Level 1"));
    ui.click("settings-back");
    open_with_models(&mut ui);
    ui.wait("the kept prompt", |ui| ui.dialog_text() == "Check these changes");
    assert_eq!(chosen(&ui), (ModelName::named("opus"), Effort::Medium));
    ui.press(if cfg!(target_os = "macos") { "secondary-escape" } else { "secondary-0" });
    ui.wait("the new starting level", |ui| chosen(ui) == (ModelName::named("sonnet"), Effort::Medium));
    assert_eq!(ui.dialog_text(), "Check these changes");
    assert!(ui.view().records().workspaces().is_empty());
}
