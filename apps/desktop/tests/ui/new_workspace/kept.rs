//! What's in the dialog, which the hub keeps until the workspace is made, files and all, so it's there when the app
//! opens again, and in any other client.

use client_core::fake_hub::World;
use client_core::{FileToSend, FilesFor};
use gpui_kit::{AppContext as _, ClipboardEntry, ClipboardItem, ExternalPaths, TestAppContext};
use protocol::attachment::MediaType;
use protocol::capability::settings::Effort;
use protocol::event::EventBody;
use protocol::fixtures::plan_mode;
use protocol::model::{ModelName, NewWorkspaceDraft, NewWorkspaceDraftToKeep, Record, Rev};
use protocol::prompt::Prompt;

use super::open_with_a_repo;
use crate::support::{CLAUDE_STARTS_WITH, Frozen, Held, Stack, Ui, open_on_the_world, wait_until};

/// What the hub keeps of the dialog.
fn kept(stack: &Stack) -> NewWorkspaceDraft {
    stack.client().records().unwrap().new_workspace_draft.unwrap()
}

/// What another client would keep for the dialog with `text` typed in it.
fn typed_elsewhere(text: &str) -> NewWorkspaceDraftToKeep {
    NewWorkspaceDraftToKeep { text: text.to_string(), ..NewWorkspaceDraftToKeep::default() }
}

fn chosen(ui: &Ui<'_>) -> (ModelName, Effort) {
    ui.cx.read_entity(&ui.dialog(), |d, _| d.chosen()).expect("the hub describes the agent the first chat runs")
}

/// The model and effort picked, plan mode and a file pasted are the first chat's, whose agent runs with them from its
/// first prompt, and the next workspace starts with the model and effort, and without plan mode or the file. What the
/// hub gives the first chat from what it keeps, and how it empties what it keeps, is the hub's rule, which its tests in
/// `new_workspace` pin, so this is the example of what the dialog has the hub keep, and of the agent running with it.
#[gpui_kit::test]
fn whats_in_the_dialog_is_there_when_the_app_opens_again_and_is_the_first_chats(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = open_with_a_repo(cx, &stack);
    let notes = stack.dir.path().join("notes.txt");
    std::fs::write(&notes, "the first line\n").unwrap();
    ui.open_new_workspace();
    assert_eq!(chosen(&ui), CLAUDE_STARTS_WITH, "what the agent's description gives a chat that names neither");
    ui.paste(ClipboardItem::from(ClipboardEntry::ExternalPaths(ExternalPaths(vec![notes].into()))));
    ui.wait("the file to be attached", |ui| ui.dialog_attached() == ["notes.txt"]);
    ui.input("effort; attached");
    ui.pick_item("new-workspace-model", "Sonnet");
    ui.pick_item("new-workspace-model", "High");
    ui.press("shift-tab");
    ui.press("escape");
    ui.wait("the hub to keep it", |_| {
        let kept = kept(&stack);
        kept.text == "effort; attached" && kept.files.len() == 1 && kept.mode == Some(plan_mode())
    });

    ui.open_again(&stack);

    ui.wait("the repository", |ui| ui.view().records().repos().len() == 1);
    ui.open_new_workspace();
    ui.wait("the file it kept", |ui| ui.dialog_attached() == ["notes.txt"]);
    assert_eq!(ui.dialog_text(), "effort; attached");
    assert!(ui.dialog_planning());
    let picked = (ModelName::named("sonnet"), Effort::High);
    assert_eq!(chosen(&ui), picked, "the model and effort it kept");
    let before = ui.view().records().workspaces().len();
    let making = Held::checkout(&stack);
    ui.press("enter");
    ui.wait("it to start making it", |_| making.runs() == 1);
    // The hub goes on keeping plan mode until the first chat has it, so it's the dialog that turns it off for the next
    // workspace.
    assert!(!ui.dialog_planning(), "Create turns plan mode off in the dialog itself");
    making.release();
    ui.wait_for_a_new_workspace(before);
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
    let chat = stack.client().session_get(&ui.active_chat()).unwrap();
    assert_eq!((chat.model, chat.effort), picked, "the first chat's model and effort");
    assert_eq!(ui.chat_mode(), Some(plan_mode()), "the first chat plans");
    let launched = ui.events().into_iter().find_map(|e| match e.body {
        EventBody::AgentInit { model, mode, .. } => Some((model, mode)),
        _ => None,
    });
    assert_eq!(launched, Some((Some("sonnet".to_string()), Some(plan_mode()))), "the agent ran with them");
    ui.wait("making it to empty what the hub keeps", |_| {
        let kept = kept(&stack);
        kept.text.is_empty() && kept.files.is_empty() && kept.mode.is_none()
    });
    assert!(ui.dialog_attached().is_empty(), "creating takes what was attached");
    ui.open_new_workspace();
    assert_eq!(chosen(&ui), picked, "the next workspace starts with the model and effort");
    assert!(!ui.dialog_planning(), "and with full access");
    assert!(!ui.shows_label("new-workspace", "Plan mode"));
}

#[gpui_kit::test]
fn a_change_made_to_the_dialog_elsewhere_shows_in_it(cx: &mut TestAppContext) {
    let mut world = World::default();
    world.repo("signals");
    let notes = FileToSend::checked("notes.txt", MediaType::Text, b"a line\n".to_vec()).unwrap();
    world.attachments.insert(notes.attachment.id.clone(), notes.data);
    let first_rev = world.after();
    let second_rev = Rev::new(first_rev.get() + 1);
    let (_fake, mut ui) = open_on_the_world(cx, world);
    ui.open_new_workspace();
    ui.input("typed here");
    ui.view().drafts().flushed().recv().unwrap();
    let changed = NewWorkspaceDraft {
        text: "typed elsewhere".to_string(),
        files: vec![notes.attachment],
        model: Some(ModelName::named("sonnet")),
        effort: Some(Effort::High),
        mode: Some(plan_mode()),
        rev: first_rev,
        ..NewWorkspaceDraft::default()
    };

    ui.view().feed().unwrap().take_record(Record::NewWorkspaceDraft(changed));

    ui.wait("what was typed elsewhere", |ui| ui.dialog_text() == "typed elsewhere");
    ui.wait("the file attached elsewhere", |ui| ui.dialog_attached() == ["notes.txt"]);
    assert!(ui.dialog_planning());
    assert_eq!(chosen(&ui), (ModelName::named("sonnet"), Effort::High));
    let cleared = NewWorkspaceDraft { rev: second_rev, ..NewWorkspaceDraft::default() };
    ui.view().feed().unwrap().take_record(Record::NewWorkspaceDraft(cleared));
    ui.wait("the dialog to empty", |ui| ui.dialog_text().is_empty() && ui.dialog_attached().is_empty());
    assert_eq!(ui.cx.read_entity(&ui.dialog(), |d, _| d.mode()), None);
}

/// A change made elsewhere while something from here is on its way to the hub waits for it, and then shows, though
/// nothing on the record changes again to say so.
#[gpui_kit::test]
fn a_change_made_to_the_dialog_elsewhere_while_something_from_here_is_on_its_way_shows_once_its_arrived(
    cx: &mut TestAppContext,
) {
    let stack = Stack::new();
    let mut ui = open_with_a_repo(cx, &stack);
    ui.open_new_workspace();
    ui.input("typed here");
    let drafts = ui.view().drafts();
    drafts.flushed().recv().unwrap();
    let pid = stack.client().hub_status().unwrap().pid;
    stack.client().new_workspace_draft_keep(&typed_elsewhere("typed elsewhere")).unwrap();
    // Arrived in client-core, but nothing has run on the main thread since, so the dialog hasn't seen it.
    let records = ui.view().feed().unwrap();
    let in_records = || records.snapshot().new_workspace_draft().map_or_default(|draft| draft.text.clone());
    wait_until("client-core to hear of the change", || in_records() == "typed elsewhere");

    let frozen = Frozen::stop(pid);
    let file = FileToSend::checked("notes.txt", MediaType::Text, b"a line".to_vec()).unwrap();
    drafts.attach(FilesFor::NewWorkspace, file);
    let heard = |ui: &Ui<'_>| ui.cx.read_entity(&ui.dialog(), |d, _| d.kept().text.clone());
    ui.wait("the dialog to hear of it", |ui| heard(ui) == "typed elsewhere");
    assert_eq!(ui.dialog_text(), "typed here", "held back while the file is on its way");
    drop(frozen);

    ui.wait("what was typed elsewhere", |ui| ui.dialog_text() == "typed elsewhere");
}

/// Has the dialog take a record kept elsewhere, of `typed` and a file, which it hasn't read back yet. A read is a
/// task, and a test's tasks run only once it lets them, so the dialog takes the record here, and what the test does
/// next comes before the read can run.
fn kept_elsewhere_with_a_file(ui: &mut Ui<'_>, stack: &Stack, typed: &str) {
    ui.open_new_workspace();
    ui.view().drafts().flushed().recv().unwrap();
    let elsewhere = stack.client();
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

/// Create doesn't wait while the files the hub kept are read back, as the hub makes the workspace from what it keeps,
/// and sends them itself. One that wasn't read back before Create was pressed, for a workspace that then can't be
/// made, is read back with the prompt, which the dialog shows again.
#[gpui_kit::test]
fn files_the_hub_kept_go_with_the_prompt_unread_or_come_back_if_the_workspace_cant_be_made(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = open_with_a_repo(cx, &stack);
    kept_elsewhere_with_a_file(&mut ui, &stack, "say:with notes");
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
    ui.wait("the dialog emptied on the hub", |_| kept(&stack).text.is_empty() && kept(&stack).files.is_empty());
    assert!(ui.dialog_attached().is_empty(), "the file wasn't brought back once it had gone");

    // Typed differently, so what the app heard before of the first can't stand in for it.
    kept_elsewhere_with_a_file(&mut ui, &stack, "say:with more notes");
    std::fs::remove_dir_all(stack.repo()).unwrap();

    ui.press("enter");

    let failed = |ui: &Ui<'_>| ui.view().error.clone().is_some_and(|e| e.contains("Couldn't create the workspace"));
    ui.wait("the workspace that can't be made to fail", |ui| failed(ui) && ui.view().busy.is_free());
    // The hub's record of the workspace it began goes once making it fails, which the feed tells the app of apart from
    // the failure's reply.
    ui.wait("nothing more made", |ui| ui.view().records().workspaces().len() == before + 1);
    assert_eq!(ui.dialog_text(), "say:with more notes");
    ui.wait("the file read back", |ui| ui.dialog_attached() == ["notes.txt"]);
    assert_eq!(kept(&stack).files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["notes.txt"]);
}

/// Plan mode comes back with the prompt, and the hub keeps all of it again as what's in the dialog.
#[gpui_kit::test]
fn a_workspace_that_cant_be_made_gives_the_prompt_back_to_the_dialog_and_the_hub_keeps_it(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = open_with_a_repo(cx, &stack);
    std::fs::remove_dir_all(stack.repo()).unwrap();

    ui.open_new_workspace();
    ui.press("shift-tab");
    ui.input("say:never sent");
    ui.press("enter");

    ui.wait("the failure", |ui| ui.view().error.is_some() && ui.view().busy.is_free());
    assert!(ui.view().error.clone().unwrap().contains("Couldn't create the workspace"));
    // The hub's record of the workspace it began goes once making it fails, which the feed tells the app of apart from
    // the failure's reply.
    ui.wait("no workspace", |ui| ui.view().records().workspaces().is_empty());
    assert!(ui.has_dialog(), "the dialog opens again to show where the prompt went");
    assert_eq!(ui.dialog_text(), "say:never sent");
    assert!(ui.dialog_planning(), "plan mode comes back with the prompt");
    ui.wait("the hub to keep it again", |_| {
        let kept = kept(&stack);
        kept.text == "say:never sent" && kept.mode == Some(plan_mode())
    });
}
