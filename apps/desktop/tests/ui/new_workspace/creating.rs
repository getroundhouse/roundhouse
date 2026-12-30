#![cfg(test)]

use std::time::Duration;

use gpui_kit::{
    AppContext as _, ClipboardEntry, ClipboardItem, ExternalPaths, Focusable as _, SharedString, TestAppContext, px,
    size,
};
use protocol::event::EventBody;
use protocol::model::{Seq, WorkspaceId, WorkspaceStatus};
use protocol::prompt::Prompt;
use protocol::worker::{PrepareWorkspace, RestoreWorkspace};
use test_hub::{TestHub, Turn};

use crate::support::{Ui, sidebar_row};

pub(super) fn open_with_a_repo(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let hub = TestHub::scripted();
    hub.project("signals");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    (hub, ui)
}

pub(super) fn prompts(ui: &Ui<'_>) -> Vec<String> {
    let prompts = ui.events().into_iter().filter_map(|event| match event.body {
        EventBody::UserPrompt { prompt: Prompt { text, .. }, .. } => Some(text),
        _ => None,
    });
    prompts.collect()
}

fn create_workspace(hub: &TestHub, ui: &mut Ui<'_>) -> WorkspaceId {
    hub.advance_clock(1_000);
    let before = ui.view().records().workspaces().len();
    ui.open_new_workspace();
    ui.click("new-workspace-empty");
    ui.wait_for_a_new_workspace(before)
}

/// What the hub gives the first chat is the hub's rule, which its tests in `new_workspace` pin. The test hub has a
/// provider besides `local`, so the dialog offers both.
#[gpui_kit::test]
fn what_was_typed_is_the_first_prompt_of_a_workspace_made_in_the_repository_and_on_the_provider_picked(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::scripted();
    hub.on_prompt(|mut turn| async move {
        turn.say(turn.text().strip_prefix("say:").unwrap_or(turn.text()).to_string());
    });
    hub.project("signals");
    hub.project("other");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("both repositories", |ui| ui.view().records().projects().len() == 2);
    let second = ui.view().records().projects()[1].id.clone();
    let made = |ui: &Ui<'_>, workspace| {
        ui.view().records().workspace(&workspace).map(|w| (w.project_id.clone(), w.provider.to_string()))
    };
    let before = ui.view().records().workspaces().len();

    ui.open_new_workspace();
    ui.input("say:on it");
    ui.press("enter");

    let workspace = ui.wait_for_a_new_workspace(before);
    assert!(!ui.has_dialog(), "Create closes the dialog");
    ui.wait_idle_with("the agent to answer the first prompt", |text| text == "on it");
    assert_eq!(prompts(&ui), ["say:on it"]);
    let first = ui.first_project_id();
    assert_eq!(made(&ui, workspace), Some((first, "local".into())), "made where the dialog opened for");

    hub.advance_clock(1_000);
    ui.open_new_workspace();
    assert_eq!(ui.dialog_text(), "", "the next workspace starts with an empty dialog");
    ui.pick("new-workspace-repo", 1);
    ui.pick("new-workspace-provider", 1);
    let before = ui.view().records().workspaces().len();
    ui.click("new-workspace-empty");
    let workspace = ui.wait_for_a_new_workspace(before);

    assert_eq!(
        made(&ui, workspace),
        Some((second, "remote".into())),
        "made in the repository and on the provider picked"
    );
    assert!(prompts(&ui).is_empty(), "nothing typed, nothing sent");
    assert!(!ui.events().iter().any(|e| matches!(e.body, EventBody::AgentStarted { .. })), "no agent was started");
}

fn copied(dir: &std::path::Path, names: &[&str]) -> ClipboardItem {
    let paths = names.iter().map(|name| {
        let path = dir.join(name);
        std::fs::write(&path, "the first line\n").unwrap();
        path
    });
    ClipboardItem::from(ClipboardEntry::ExternalPaths(ExternalPaths(paths.collect())))
}

/// The app keeps what's in the dialog until the workspace is made, so an in-memory hub will do. A workspace made a pane
/// behind it would focus its composer, but the keys stay with the dialog.
#[gpui_kit::test]
fn switching_workspaces_keeps_the_draft_and_moves_focus(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspaces = ["ledger", "points"].map(|name| {
        let workspace = hub.workspace(&project, name);
        hub.chat(&workspace, Turn::Idle, Vec::new());
        workspace
    });
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("a workspace", |ui| ui.transcript().is_some());
    let showing = ui.view().selected().cloned().unwrap();
    let other = workspaces.into_iter().find(|w| *w != showing).unwrap();
    let files = tempfile::tempdir().unwrap();

    ui.press("secondary-n");
    ui.wait("the new workspace pane", |ui| ui.has("new-workspace-writing"));
    ui.input("half a thought");
    ui.press("escape");
    assert!(!ui.has("new-workspace-writing"), "Escape closes it");
    let view = ui.view();
    assert!(ui.is_free() && view.latest_error().is_none(), "closing asks nothing of the hub, so makes nothing");
    ui.open_new_workspace();
    assert_eq!(ui.dialog_text(), "half a thought", "what was typed is there next time");

    ui.paste(copied(files.path(), &["notes.txt"]));
    ui.wait("the pasted file", |ui| ui.dialog_attached() == ["notes.txt"]);
    assert_eq!(ui.dialog_text(), "half a thought", "a copied file isn't text");
    ui.click(SharedString::from("new-workspace-add"));
    ui.click_menu_item("Attach files…");
    ui.wait("the file picker", |ui| ui.cx.did_prompt_for_paths());
    let chosen = files.path().join("plan.txt");
    std::fs::write(&chosen, "a plan\n").unwrap();
    ui.cx.simulate_path_prompt_response(|_| Some(vec![chosen.clone()]));
    ui.wait("the file chosen from the menu", |ui| ui.dialog_attached() == ["notes.txt", "plan.txt"]);

    ui.press("shift-tab");
    assert!(ui.dialog_planning(), "Shift-Tab turns plan mode on");
    assert!(ui.shows_label("new-workspace", "Plan mode"), "the dialog shows it");
    assert_eq!(ui.dialog_text(), "half a thought", "Shift-Tab types nothing");
    ui.click(SharedString::from("new-workspace-add"));
    ui.click_menu_item("Plan mode");
    assert!(!ui.dialog_planning(), "the menu turns it off");
    ui.click(SharedString::from("new-workspace-add"));
    ui.click_menu_item("Plan mode");
    assert!(ui.dialog_planning(), "and on again");

    ui.input(" next");
    // As a workspace being made is selected once it's ready.
    let view = ui.view.clone();
    ui.cx.update_entity(&view, |v, cx| v.select(other.clone(), cx));
    ui.wait("the other workspace's pane", |ui| ui.transcript().is_some() && ui.view().selected() == Some(&other));
    ui.input("another task");
    assert_eq!(ui.composer_text(), "another task", "selecting a workspace focuses it");
    ui.open_new_workspace();
    assert_eq!(ui.dialog_text(), "half a thought next");
    assert_eq!(ui.dialog_attached(), ["notes.txt", "plan.txt"]);
    assert!(ui.dialog_planning());
    ui.press("escape");
    ui.wait_for_editable_draft();
    ui.input(" here");
    assert_eq!(ui.composer_text(), "another task here");
}

/// Each has the keys once it shows.
#[gpui_kit::test]
fn what_was_opened_while_a_workspace_is_made_stays_showing_once_it_is(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_with_a_repo(cx);
    hub.on_prompt(|mut turn| async move {
        turn.say(turn.text().strip_prefix("say:").unwrap_or(turn.text()).to_string());
    });
    let first = create_workspace(&hub, &mut ui);
    let second = create_workspace(&hub, &mut ui);
    let making = hub.hold_worker().of::<PrepareWorkspace>().of::<RestoreWorkspace>();
    // Starts making one more, and waits until the stand-in worker holds it.
    let start_making = |ui: &mut Ui<'_>, runs: usize, typed: &str| {
        hub.advance_clock(1_000);
        ui.open_new_workspace();
        if typed.is_empty() {
            ui.click("new-workspace-empty");
        } else {
            ui.input(typed);
            ui.press("enter");
        }
        ui.wait(&format!("it to start making workspace {}", runs + 2), |_| making.runs() == runs);
    };
    let made = |ui: &Ui<'_>, count: usize| ui.view().records().workspaces().len() == count && ui.is_free();

    start_making(&mut ui, 1, "say:on it");
    ui.click(sidebar_row(&first));
    making.release();

    ui.wait("the third workspace", |ui| made(ui, 3));
    assert_eq!(ui.view().selected(), Some(&first), "the one chosen meanwhile stays showing");
    let third =
        ui.view().records().workspaces().iter().map(|w| w.id.clone()).find(|id| ![&first, &second].contains(&id));
    let third = third.unwrap();
    ui.wait("the third workspace's chat to have its prompt", |_| {
        hub.chats(&third).iter().any(|row| {
            hub.events_from(&row.id, protocol::model::Seq::default())
                .iter()
                .any(|event| matches!(&event.body, EventBody::UserPrompt { prompt, .. } if prompt.text == "say:on it"))
        })
    });

    making.hold_again();
    start_making(&mut ui, 2, "");
    ui.press("secondary-,");
    ui.wait("Settings", |ui| ui.has("settings-back"));
    making.release();

    ui.wait("the fourth workspace", |ui| made(ui, 4));
    assert_eq!(ui.view().selected(), Some(&first), "the one under Settings stays under it");
    ui.press("escape");
    ui.input("here");
    assert_eq!(ui.composer_text(), "here", "and has the keys once Settings goes");

    making.hold_again();
    start_making(&mut ui, 3, "");
    ui.click("home");
    making.release();

    ui.wait("the fifth workspace", |ui| made(ui, 5));
    assert!(ui.has("home-page"), "Home stays showing");
    ui.input("a name no workspace has");
    ui.wait("Home's search to have the keys", |ui| ui.has("home-nothing"));
}

#[gpui_kit::test]
fn a_file_can_start_a_workspace_on_its_own(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_with_a_repo(cx);
    let dir = tempfile::tempdir().unwrap();
    ui.open_new_workspace();
    ui.allow_motion();
    ui.paste(copied(dir.path(), &["brief.txt"]));
    ui.wait("the attached file", |ui| ui.on("new-workspace-create"));
    assert!(!ui.has("new-workspace-empty"));
    ui.press("enter");
    ui.play(look::motion::LIFT / 3);
    ui.wait_for_a_new_workspace(0);
    ui.wait("the file in the first prompt", |ui| {
        ui.events().iter().any(|event| {
            matches!(&event.body, EventBody::UserPrompt { prompt, .. }
            if prompt.text.is_empty() && prompt.files.len() == 1 && prompt.files[0].name == "brief.txt")
        })
    });
    assert!(ui.attached().is_empty());
}

#[gpui_kit::test]
fn return_never_creates_an_empty_workspace(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_with_a_repo(cx);
    ui.open_new_workspace();
    assert!(!ui.has_dialog());
    assert!(ui.has("new-workspace-empty"));
    ui.press("enter");
    ui.input("  ");
    assert!(!ui.has("new-workspace-empty"));
    ui.press("enter");
    assert!(ui.is_free() && ui.view().records().workspaces().is_empty());
    assert!(!ui.on("new-workspace-create"));
    ui.press("secondary-a");
    ui.press("backspace");
    assert!(ui.has("new-workspace-empty"));
    ui.click("new-workspace-empty");
    ui.wait_for_a_new_workspace(0);
    assert!(prompts(&ui).is_empty());
}

#[gpui_kit::test]
fn the_prompt_lands_where_the_chat_draws_it_even_in_a_narrow_window(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_with_a_repo(cx);
    let detail = hub.wire().hold_seven_requests("Workspaces.detail");
    let making = hub.hold_worker().of::<PrepareWorkspace>();
    ui.cx.simulate_window_resize(ui.handle, size(px(950.0), px(800.0)));
    ui.frame();
    ui.open_new_workspace();
    ui.allow_motion();
    ui.input("Keep the badge visible on a narrow screen");
    ui.press("enter");
    ui.play(look::motion::LIFT);
    let preview = ui.bounds("lifting-prompt");
    making.release();
    ui.wait("the first prompt in the chat", |ui| ui.shown("bubble/").len() == 1);
    ui.wait("the request for the detail", |_| detail.held() > 0);
    assert!(!ui.has("sidebar-tab-all-files"));
    for step in 0..=1 {
        if step > 0 {
            detail.let_go();
            ui.wait("the files", |ui| ui.has("sidebar-tab-all-files"));
            ui.play(look::motion::PANEL);
        }
        let bubble = ui.shown("bubble/").remove(0);
        let landed = ui.bounds(bubble);
        assert_eq!(preview.top(), landed.top());
        assert_eq!(preview.right(), landed.right());
        assert_eq!(preview.bottom(), landed.bottom());
    }
}

#[gpui_kit::test]
fn one_editor_keeps_the_follow_up_separate_while_the_hub_makes_the_workspace(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_with_a_repo(cx);
    let making = hub.hold_worker().of::<PrepareWorkspace>();
    ui.open_new_workspace();
    let focus = ui.cx.read_entity(&ui.dialog(), gpui_kit::Focusable::focus_handle);
    ui.allow_motion();
    ui.input("The first task");
    let before = ui.bounds("new-workspace");
    ui.press("enter");
    ui.play(look::motion::LIFT / 2);
    let during = ui.bounds("new-workspace");
    ui.input("Check this too");
    ui.play(look::motion::LIFT / 2);
    let after = ui.bounds("new-workspace");
    assert!(before.top() < during.top() && during.top() < after.top());
    ui.press("enter");
    ui.wait("the workspace to be under way", |_| making.runs() == 1);
    ui.wait("the published workspace", |ui| ui.view().records().workspaces().len() == 1);
    let id = ui.view().records().workspaces()[0].id.clone();
    assert!(ui.has(sidebar_row(&id)));
    assert!(!ui.has(SharedString::from(format!("creating-{id}"))));
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
    ui.click(sidebar_row(&id));
    ui.wait("the draft in progress", |ui| ui.has("new-workspace-writing"));
    let dir = tempfile::tempdir().unwrap();
    ui.paste(copied(dir.path(), &["extra.txt"]));
    ui.wait("the second attachment", |ui| {
        !ui.labelled("extra.txt").is_empty() || ui.texts_shown().contains("extra.txt")
    });
    ui.press("left");
    let directory = hub.wire().held_workspaces.clone();
    directory.hold();
    making.release();
    ui.wait("the chat before the directory catches up", |ui| {
        directory.held() > 0 && ui.is_free() && ui.view().selected() == Some(&id) && ui.transcript().is_some()
    });
    assert_eq!(ui.view().records().workspace(&id).unwrap().status, WorkspaceStatus::Creating);
    directory.let_go();
    ui.wait("the ready row", |ui| {
        ui.view().records().workspace(&id).is_some_and(|w| w.status == WorkspaceStatus::Ready)
    });
    assert_eq!(ui.wait_for_a_new_workspace(0), id);
    let pane = ui.pane().unwrap();
    assert_eq!(focus, ui.cx.read_entity(&pane, |p, cx| p.composer().focus_handle(cx)));
    ui.input("X");
    assert_eq!(ui.composer_text(), "Check this toXo");
    assert_eq!(ui.attached(), ["extra.txt"]);
    ui.wait("just the first prompt", |ui| prompts(ui) == ["The first task"]);
    assert_eq!(ui.view().records().workspaces().len(), 1);
}

#[gpui_kit::test]
fn retry_reads_the_first_prompt_once_and_leaves_the_follow_up_in_the_composer(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_with_a_repo(cx);
    ui.view().hub().set_chat_retry_delays([Duration::ZERO; 3]);
    let fail_reads = || {
        for _ in 0..4 {
            hub.wire().disconnect_after_next_seven("Transcripts.follow");
        }
    };
    fail_reads();
    let making = hub.hold_worker().of::<PrepareWorkspace>();
    ui.open_new_workspace();
    ui.input("The first task");
    ui.press("enter");
    ui.wait("the workspace to be under way", |_| making.runs() == 1);
    ui.input("Check this too");
    making.release();
    ui.wait_for_a_new_workspace(0);
    ui.wait("Retry beside the confirmation", |ui| ui.has("first-prompt-saved") && ui.on("retry-chat"));
    assert!(ui.view().hub().caught_up());
    assert!(!ui.has("chat-connection"));
    assert_eq!(ui.composer_text(), "Check this too");
    ui.click("retry-chat");
    ui.wait("the saved prompt in the chat", |ui| prompts(ui) == ["The first task"] && !ui.has("retry-chat"));
    assert!(!ui.has("first-prompt-saved"));

    fail_reads();
    crate::catching_up::connect_again(&mut ui);
    ui.wait("the disconnected chat on its tab", |ui| ui.has("chat-connection"));
    assert_eq!(prompts(&ui), ["The first task"]);
    assert!(!ui.has("chat-load-error"));
    ui.click("chat-connection");
    ui.click("retry-chat");
    ui.wait("the tab to clear", |ui| !ui.has("chat-connection") && !ui.has("retry-chat"));
    ui.wait_for_commands();
    assert_eq!(ui.composer_text(), "Check this too");
    let chat = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.chat_id().clone());
    let events = hub.events_from(&chat, Seq::FIRST);
    assert_eq!(events.iter().filter(|e| matches!(e.body, EventBody::UserPrompt { .. })).count(), 1);
}
