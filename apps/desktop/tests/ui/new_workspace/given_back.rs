//! One whose workspace couldn't be made at all is in `kept.rs`, since the hub keeps it again.

use std::path::Path;

use client_core::FileToSend;
use desktop::new_workspace::Request;
use gpui_kit::{AppContext as _, ClipboardEntry, ClipboardItem, ExternalPaths, TestAppContext};
use protocol::attachment::{MAX_PER_PROMPT, MediaType};
use protocol::capability::settings::Effort;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::AgentKind;
use protocol::prompt::Prompt;
use protocol::worker::{PrepareWorkspace, RestoreWorkspace};
use test_hub::{TestHub, WorkerAnswer};

use super::prompts;
use crate::support::{CLAUDE_STARTS_WITH, Ui, sidebar_row, with_a_chat};

fn open_with_a_repo(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let hub = TestHub::new();
    hub.project("signals");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    (hub, ui)
}

fn file(name: &str) -> FileToSend {
    FileToSend::checked(name, MediaType::Text, b"a line\n".to_vec()).unwrap()
}

fn copied(dir: &Path, count: usize) -> ClipboardItem {
    let paths = (0..count).map(|i| {
        let path = dir.join(format!("file-{i}.txt"));
        std::fs::write(&path, "a line\n").unwrap();
        path
    });
    ClipboardItem::from(ClipboardEntry::ExternalPaths(ExternalPaths(paths.collect())))
}

#[gpui_kit::test]
fn a_failed_file_can_be_dismissed_in_the_new_workspace_dialog(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_with_a_repo(cx);
    ui.open_new_workspace();
    ui.input("Start here");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty.txt");
    std::fs::write(&path, "").unwrap();
    ui.paste(ClipboardItem::from(ClipboardEntry::ExternalPaths(ExternalPaths(vec![path].into()))));
    ui.wait("an explanation beside the file", |ui| !ui.labelled("empty.txt wasn’t attached. Empty file").is_empty());
    assert!(ui.view().error.is_none());
    ui.click_label("Dismiss error for empty.txt");
    assert_eq!(ui.dialog_text(), "Start here");
    assert!(ui.dialog_attached().is_empty());
    assert!(ui.labelled("Dismiss error for empty.txt").is_empty());
}

/// The hub has lost a file's bytes, so it can't copy it.
#[gpui_kit::test]
fn a_prompt_the_hub_couldnt_give_the_new_chat_whole_goes_back_to_the_dialog(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_with_a_repo(cx);
    let files = tempfile::tempdir().unwrap();
    ui.open_new_workspace();
    ui.paste_text("say:with notes");
    ui.paste(copied(files.path(), 1));
    ui.wait("the file to be attached", |ui| ui.dialog_attached().len() == 1);
    ui.view().drafts().flushed().recv().unwrap();
    hub.attachments().lose_draft_bytes();
    let before = ui.view().records().workspaces().len();

    ui.press("enter");

    ui.wait_for_a_new_workspace(before);
    ui.wait("the full draft is available from the chat", |ui| ui.has("first-prompt-recovery"));
    ui.click("first-prompt-recovery");
    ui.wait("the draft again", |ui| ui.has("new-workspace-writing") && ui.dialog_text() == "say:with notes");
    assert!(ui.view().error.is_none());
    assert_eq!(ui.dialog_attached(), ["file-0.txt"]);
    assert_eq!(ui.composer_text(), "", "nothing went to the new chat's composer");
}

fn create(ui: &mut Ui<'_>, prompt: Prompt<FileToSend>) {
    let chosen = (Some(CLAUDE_STARTS_WITH.0), Some(CLAUDE_STARTS_WITH.1));
    let request = Request::new(ui.first_project_id(), prompt, AgentKind::Claude, chosen, None);
    let view = ui.view.clone();
    ui.cx.update_entity(&view, |v, cx| v.create_workspace(request, cx)).unwrap();
}

/// More than a prompt carries can't come from the dialog, but a request can hold them, and the hub refuses them before
/// making anything, so all of it goes back.
#[gpui_kit::test]
fn files_given_back_to_the_dialog_fit_as_many_as_a_prompt_carries_and_it_says_which_didnt(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_with_a_repo(cx);
    let client = hub.connect("test").unwrap();
    ui.open_new_workspace();
    ui.press("escape");
    let before = ui.view().records().workspaces().len();

    // Files and no text, which the hub keeps as what's in the dialog all the same.
    let too_many = (0..=MAX_PER_PROMPT).map(|i| file(&format!("file-{i}.txt"))).collect();
    create(&mut ui, Prompt::carrying("", too_many));

    ui.wait("too many back in the dialog", |ui| !ui.has_dialog() && ui.dialog_attached().len() == MAX_PER_PROMPT);
    let last = format!("file-{MAX_PER_PROMPT}.txt");
    ui.wait("which of too many didn't fit", |ui| ui.view().error.clone().is_some_and(|e| e.contains(&last)));
    assert_eq!(ui.view().records().workspaces().len(), before, "too many: nothing was made");
    ui.wait("the hub to keep those that fit", |_| {
        let kept = client.records().unwrap().new_workspace_draft.unwrap();
        kept.text.is_empty() && kept.files.len() == MAX_PER_PROMPT
    });

    // Emptied of the error, so what comes next comes from the next case.
    ui.press("escape");
    let view = ui.view.clone();
    ui.cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.error = None;
            cx.notify();
        });
    });
    hub.on_worker_request(|_: &PrepareWorkspace| {
        Some(WorkerAnswer::Now(Err(ApiError::new(ErrorCode::Worker, "repository is gone"))))
    });

    create(&mut ui, Prompt::carrying("say:one more", vec![file("earlier.txt")]));

    ui.wait("one more back in the full dialog", |ui| !ui.has_dialog() && ui.dialog_text() == "say:one more");
    let attached = ui.dialog_attached();
    assert_eq!(attached.len(), MAX_PER_PROMPT, "one more: as many as fit");
    assert_eq!(attached[0], "earlier.txt", "what was given back goes first");
    let last = format!("file-{}.txt", MAX_PER_PROMPT - 1);
    assert!(!attached.contains(&last));
    ui.wait("which of the full dialog's didn't fit", |ui| ui.view().error.clone().is_some_and(|e| e.contains(&last)));
}

/// Made from another workspace, so the new one's pane is made after the prompt comes back.
#[gpui_kit::test]
fn a_failed_first_prompt_stays_in_its_chat_when_another_workspace_is_chosen(cx: &mut TestAppContext) {
    let hub = TestHub::builder().agent_offers(crate::support::agent_offers()).build();
    let mut models = protocol::fixtures::claude_models();
    hub.offer_models(AgentKind::Claude, &models);
    let project = hub.project("signals");
    let first = with_a_chat(&hub, &project, "ledger");
    let second = with_a_chat(&hub, &project, "points");
    let files = tempfile::tempdir().unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the second workspace", |ui| ui.view().selected() == Some(&second) && ui.pane().is_some());
    let making = hub.hold_worker().of::<PrepareWorkspace>().of::<RestoreWorkspace>();

    hub.advance_clock(1_000);
    ui.open_new_workspace();
    ui.wait("Opus at High", |ui| {
        ui.cx.read_entity(&ui.dialog(), |d, _| d.chosen())
            == Some((protocol::model::ModelName::named("opus"), Effort::High))
    });
    ui.paste(copied(files.path(), 1));
    ui.wait("the file to be attached", |ui| ui.dialog_attached() == ["file-0.txt"]);
    ui.press("shift-tab");
    ui.paste_text("say:held back");
    ui.press("enter");
    ui.wait("it to start making it", |_| making.runs() == 1);
    ui.click(sidebar_row(&first));
    // The catalog changed after the original choice was validated. Never rerank a submitted prompt.
    for offer in &mut models.offered {
        offer.efforts.retain(|effort| effort.id() != &Effort::High);
    }
    hub.offer_models(AgentKind::Claude, &models);
    making.release();

    ui.wait("the workspace to be made", |ui| ui.is_free() && ui.view().records().workspaces().len() == 3);
    assert_eq!(ui.view().selected(), Some(&first), "a failed submission leaves the selection alone");
    let made = ui.view().records().workspaces().iter().find(|w| w.id != first && w.id != second).unwrap().id.clone();
    ui.click(sidebar_row(&made));
    ui.cx.executor().advance_clock(look::motion::LIFT);
    ui.wait("the recovery action", |ui| ui.has("first-prompt-recovery"));
    ui.wait("the prompt in the new chat's composer", |ui| ui.composer_text() == "say:held back");
    assert_eq!(ui.attached(), ["file-0.txt"]);
    ui.wait("plan mode in the new chat", |ui| ui.chat_mode() == Some(protocol::fixtures::plan_mode()));
    assert!(ui.view().error.is_none(), "the error stays with its chat");
    assert!(prompts(&ui).is_empty(), "nothing was sent without the effort chosen");
}
