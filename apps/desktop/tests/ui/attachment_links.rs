#![cfg(test)]

use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{AppContext as _, TestAppContext};
use protocol::attachment::{Attachment, MediaType};
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::event::EventBody;
use protocol::model::{FileContents, SessionStatus, WorkspaceStatus};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::{AttachmentWritten, WorkerRequest, WorkerResponse};
use test_hub::events::{finished_turn, first_turn, text};
use test_hub::{TestHub, WorkerAnswer};

use crate::all_files::{shown_text, viewer};
use crate::attachments::open_scripted_attached_chat_six;
use crate::support::{Ui, direct_source, sidebar_row, with_a_chat};

fn on_seven<'a>(cx: &'a mut TestAppContext, hub: &TestHub) -> (tempfile::TempDir, Ui<'a>) {
    hub.wire().refuse(
        |request| matches!(request, ClientRequest::AttachmentLocate(_)),
        ApiError::new(ErrorCode::Unsupported, "legacy lookup disabled"),
    );
    let (dir, source) = direct_source(hub);
    (dir, Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven())))
}

#[gpui_kit::test]
fn clicking_a_sent_text_file_opens_the_current_contents_at_the_path_the_worker_chose(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    hub.update_workspace(&workspace, |w| w.path = Some(root.to_str().unwrap().into()));
    let first = worker::attachments::write(&root, "layout #1.log", b"older").unwrap();
    let path = ".context/attachments/layout #1 (2).log";
    hub.on_worker_request(move |request| {
        if let WorkerRequest::FileRead(read) = request
            && read.file == path
        {
            assert_eq!(root, std::path::Path::new(&read.path));
            let text = std::fs::read_to_string(root.join(path)).unwrap();
            return Some(WorkerAnswer::Now(Ok(WorkerResponse::FileContents(FileContents::Text {
                text,
                version: None,
            }))));
        }
        let WorkerRequest::AttachmentWrite(write) = request else { return None };
        assert_eq!(root, std::path::Path::new(&write.path));
        let placed = worker::attachments::write(&root, &write.name, write.data.as_slice()).unwrap();
        let written = AttachmentWritten { path: placed.to_str().unwrap().into() };
        Some(WorkerAnswer::Now(Ok(WorkerResponse::AttachmentWritten(written))))
    });
    hub.on_prompt(|mut turn| async move {
        turn.say("Seen.");
    });
    let (_client, mut ui) = on_seven(cx, &hub);
    ui.wait("the chat", |ui| ui.transcript().is_some());
    ui.attach_a_file("layout #1.log", "as sent");
    ui.press("enter");
    ui.wait_idle_with("the attached log to reach the agent", |text| text == "Seen.");
    assert_eq!(hub.attachments().count_in_session(&chat), 0, "the hub has released the original bytes");
    assert_eq!(std::fs::read(first).unwrap(), b"older");
    assert_eq!(std::fs::read(dir.path().join(path)).unwrap(), b"as sent");
    std::fs::write(dir.path().join(path), "since edited").unwrap();

    click_only_attachment(&mut ui);

    ui.wait("the log in the file tab", |ui| shown_text(ui).as_deref() == Some("since edited"));
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()).as_deref(), Some(path));
    assert_eq!(ui.cx.opened_url(), None);
    assert_eq!(hub.asked().count("attachment_locate"), 0);
    let writes = hub.worker(&workspace).asked().into_iter().filter(|r| matches!(r, WorkerRequest::AttachmentWrite(_)));
    assert_eq!(writes.count(), 1);
}

#[gpui_kit::test]
fn a_prompt_without_a_saved_path_doesnt_open_another_file_of_the_same_name(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let file = Attachment { id: "log".into(), name: "build.log".into(), media_type: MediaType::Text, size_bytes: 3 };
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let prompt = EventBody::UserPrompt {
        client_msg_id: None,
        prompt: Prompt::carrying(String::new(), vec![file.clone()]),
        from: PromptFrom::Person,
    };
    let chat =
        hub.chat(&workspace, SessionStatus::Idle, first_turn(prompt, [text("seen", "Seen."), finished_turn(3, 0.01)]));
    hub.set_worktree_file(".context/attachments/build.log", FileContents::Text { text: "two".into(), version: None });
    let (_client, mut ui) = on_seven(cx, &hub);
    ui.wait("the recorded prompt", |ui| ui.shown("bubble/").len() == 1);

    click_only_attachment(&mut ui);
    ui.wait("the attachment is missing", |ui| {
        ui.view().error.as_deref() == Some("Couldn't open build.log: no attachment log")
    });
    hub.attachments().add_to_session(&chat, &file, b"one".to_vec());
    click_only_attachment(&mut ui);
    ui.wait("why the file can't open", |ui| {
        ui.view().error.as_deref() == Some("build.log hasn't been saved in this workspace")
    });
    let place = |path| hub.hub().store().set_attachment_placed_at(&chat, &file.id, path).unwrap();
    place("/workspaces/ledger-other/build.log");
    click_only_attachment(&mut ui);
    ui.wait("the path refused", |ui| ui.view().error.as_deref() == Some("build.log isn't in this worktree"));
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()), None);
    assert_eq!(hub.asked().count("workspace_file_read"), 0);

    place("/workspaces/ledger/.context/attachments/build (2).log");
    click_only_attachment(&mut ui);
    ui.wait("the missing file in its tab", |ui| {
        ui.cx.read_entity(&viewer(ui), |view, _| view.unshown_reason()).as_deref() == Some("This file isn't there now")
    });
    assert_eq!(hub.asked().count("attachment_locate"), 0);
}

#[gpui_kit::test]
fn a_late_location_cannot_take_the_file_tab_after_navigation_or_a_worktree_change(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_scripted_attached_chat_six(cx);
    ui.attach_a_file("notes.txt", "the plan");
    ui.press("enter");
    ui.wait_idle_with("the notes to reach the agent", |text| text == "attached: notes.txt: the plan");
    let pane = ui.pane().unwrap();
    let first = ui.active_chat();
    let workspace = ui.view().selected().unwrap().clone();
    let second = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let other = with_a_chat(&hub, &ui.first_project_id(), "elsewhere");
    ui.wait("both chats and workspaces", |ui| ui.open_chats().len() == 2 && ui.has(sidebar_row(&other)));
    let held = hub.wire().hold(|r| matches!(r, ClientRequest::AttachmentLocate(_)));
    let click = |ui: &mut Ui<'_>| {
        held.hold();
        click_only_attachment(ui);
        ui.wait("the lookup", |_| held.held() == 1);
    };
    let finish = |ui: &mut Ui<'_>| {
        held.let_go();
        ui.wait("the lookup released", |_| held.held() == 0);
        crate::catching_up::throughout(ui, "the late lookup leaves the file tab alone", |ui| {
            ui.cx.read_entity(&pane, |pane, _| pane.file_tab()).is_none()
        });
    };

    click(&mut ui);
    ui.show_chat(&second);
    finish(&mut ui);

    ui.show_chat(&first);
    click(&mut ui);
    for status in [WorkspaceStatus::Archiving, WorkspaceStatus::Ready] {
        hub.update_workspace(&workspace, |w| w.status = status);
        ui.wait("the worktree status", |ui| ui.cx.read_entity(&pane, |p, _| p.workspace().status == status));
    }
    finish(&mut ui);

    click(&mut ui);
    ui.click(sidebar_row(&other));
    ui.wait("the other workspace", |ui| ui.view().selected() == Some(&other) && ui.pane().is_some());
    finish(&mut ui);
}

#[gpui_kit::test]
fn a_hub_too_old_to_locate_text_attachments_is_asked_only_once_per_connection(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_scripted_attached_chat_six(cx);
    let first = AtomicBool::new(true);
    hub.wire().refuse(
        move |r| matches!(r, ClientRequest::AttachmentLocate(_)) && first.swap(false, Ordering::SeqCst),
        ApiError::new(ErrorCode::Unsupported, "unknown request"),
    );
    hub.set_worktree_file(
        ".context/attachments/notes.txt",
        FileContents::Text { text: "the plan".into(), version: None },
    );
    ui.attach_a_file("notes.txt", "the plan");
    ui.press("enter");
    ui.wait_idle_with("the notes to reach the agent", |text| text == "attached: notes.txt: the plan");

    assert_eq!(hub.asked().count("attachment_locate"), 0, "drawing a prompt needs no path lookup");
    click_only_attachment(&mut ui);

    let why = "Couldn't open notes.txt: this hub can't do that until it's updated";
    ui.wait("why the file can't open", |ui| ui.view().error.as_deref() == Some(why));
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()), None);
    click_only_attachment(&mut ui);
    crate::catching_up::throughout(&mut ui, "the card stays off", |_| hub.asked().count("attachment_locate") == 1);

    let before = ui.view().hub().round();
    crate::catching_up::connect_again(&mut ui);
    ui.wait("the new connection to catch up", |ui| {
        ui.view().hub().round() != before && matches!(ui.view().linking(), desktop::app::Linking::Ready)
    });
    click_only_attachment(&mut ui);
    ui.wait("the file on the new connection", |ui| shown_text(ui).as_deref() == Some("the plan"));
    assert_eq!(hub.asked().count("attachment_locate"), 2);
}

/// The kit doesn't expose the card to tests. It's the only thing in this prompt.
fn click_only_attachment(ui: &mut Ui<'_>) {
    let [bubble] = &ui.shown("bubble/")[..] else { panic!("one prompt") };
    ui.click(bubble.clone());
}
