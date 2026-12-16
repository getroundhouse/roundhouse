#![cfg(test)]

use std::io::Cursor;

use client_core::FileToSend;
use gpui_kit::component::TITLE_BAR_HEIGHT;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, ClipboardEntry, ClipboardItem, ElementId, ExternalPaths, Image, ImageFormat, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, SharedString, TestAppContext, point, px, size,
};
use protocol::attachment::{Attachment, MediaType};
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::event::EventBody;
use protocol::model::{AttachmentId, FileContents, SessionStatus};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::{AttachmentWritten, WorkerRequest, WorkerResponse};
use test_hub::events::{finished_turn, first_turn, text};
use test_hub::{AgentTurn, TestHub, WorkerAnswer};
use transcript::TranscriptEvent;

use crate::support::{Ui, scripted_workspace};

/// Real, so the app can read its size, as it does for any image it shows.
pub(crate) fn png() -> Vec<u8> {
    encoded(image::ImageFormat::Png)
}

fn encoded(format: image::ImageFormat) -> Vec<u8> {
    sized(4, 3, format)
}

fn sized(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255])).write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

fn describe_attached(turn: &AgentTurn) -> String {
    if turn.prompt.files.is_empty() {
        return "nothing attached".to_string();
    }
    let parts: Vec<String> = turn
        .prompt
        .files
        .iter()
        .map(|file| {
            let bytes = turn.attachment_bytes(&file.path).expect("hub wrote attachment to worker");
            let (name, media) = (&file.attachment.name, file.attachment.media_type);
            if media.is_bitmap() {
                format!("{} {} bytes | {name}: on disk, {} bytes", media.mime(), bytes.len(), bytes.len())
            } else if media == MediaType::Text {
                let line = std::str::from_utf8(&bytes).unwrap().lines().next().unwrap_or_default();
                format!("{name}: {line}")
            } else {
                format!("{name}: on disk, {} bytes", bytes.len())
            }
        })
        .collect();
    format!("attached: {}", parts.join(" | "))
}

fn open_scripted_attached_chat(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let (hub, ui) = scripted_workspace(cx);
    hub.on_prompt(|mut turn| async move {
        let reply = describe_attached(&turn);
        turn.say(reply);
    });
    (hub, ui)
}

/// Some apps copy a screenshot as a TIFF, which the agent can't be given.
#[gpui_kit::test]
fn a_pasted_image_goes_with_the_prompt_and_the_agent_sees_it_and_a_tiff_goes_as_a_png(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_scripted_attached_chat(cx);

    ui.paste(ClipboardItem::from(Image::from_bytes(ImageFormat::Png, png())));
    ui.wait("the image to be attached", |ui| ui.attached() == ["Pasted image.png"]);
    assert_eq!(ui.composer_text(), "", "a pasted image isn't text");
    ui.paste_text("attached");
    ui.press("enter");

    let len = png().len();
    let said = format!("attached: image/png {len} bytes | Pasted image.png: on disk, {len} bytes");
    ui.wait_idle_with("the agent to see the image", |text| text == said);
    assert!(ui.attached().is_empty(), "sending takes what was attached");
    let carried = ui.events().into_iter().find_map(|e| match e.body {
        EventBody::UserPrompt { prompt: Prompt { files: attachments, .. }, .. } => attachments.into_iter().next(),
        _ => None,
    });
    let carried = carried.expect("the prompt carries the image");
    assert_eq!(hub.connect("test").unwrap().attachment_read(&ui.active_chat(), &carried.id).unwrap(), png());

    ui.paste(ClipboardItem::from(Image::from_bytes(ImageFormat::Tiff, encoded(image::ImageFormat::Tiff))));
    ui.wait("the TIFF to be attached", |ui| ui.attached() == ["Pasted image.png"]);
    ui.paste_text("attached");
    ui.press("enter");
    // The first turn's words start the same, so it's the second turn's that are waited for.
    ui.wait_idle_with("the agent to see the TIFF as a PNG", |text| {
        text.strip_prefix(said.as_str()).is_some_and(|second| second.starts_with("attached: image/png "))
    });
}

fn open_two_chats_on_a_hub(
    cx: &mut TestAppContext,
) -> (TestHub, Ui<'_>, protocol::model::SessionId, protocol::model::SessionId) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let first = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let second = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the chats", |ui| ui.transcript().is_some() && ui.open_chats().len() == 2);
    ui.show_chat(&first);
    (hub, ui, first, second)
}

#[gpui_kit::test]
fn files_chosen_from_the_add_menu_are_attached(cx: &mut TestAppContext) {
    let (hub, chat) = crate::support::one_chat(SessionStatus::Idle, Vec::new());
    let mut ui = crate::support::open_on_the_chat(cx, &hub, &chat);
    let dir = tempfile::tempdir().unwrap();
    let (notes, shot) = (dir.path().join("notes.txt"), dir.path().join("shot.png"));
    std::fs::write(&notes, "the plan\n").unwrap();
    std::fs::write(&shot, png()).unwrap();

    ui.click(SharedString::from("add"));
    ui.click_menu_item("Attach files…");
    ui.wait("the file picker", |ui| ui.cx.did_prompt_for_paths());
    ui.cx.simulate_path_prompt_response(|asked| {
        assert!(asked.files && asked.multiple && !asked.directories, "it asks for any number of files");
        Some(vec![notes.clone(), shot.clone()])
    });
    ui.wait("the files to be attached", |ui| ui.attached() == ["notes.txt", "shot.png"]);
}

#[gpui_kit::test]
fn copied_files_of_any_kind_attach_by_name_and_a_folder_says_why_it_cant(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_scripted_attached_chat(cx);
    let dir = tempfile::tempdir().unwrap();
    let (log, blob, folder) = (dir.path().join("build.log"), dir.path().join("blob.bin"), dir.path().join("notes"));
    std::fs::write(&log, "error at line 42\n").unwrap();
    std::fs::write(&blob, [0, 1, 2]).unwrap();
    std::fs::create_dir(&folder).unwrap();

    let copied = ExternalPaths(vec![log, blob, folder].into());
    ui.paste(ClipboardItem::from(ClipboardEntry::ExternalPaths(copied)));

    ui.wait("the refusal", |ui| ui.view().error.is_some());
    assert!(ui.view().error.clone().unwrap().contains("Couldn't attach notes: a folder can't be attached"));
    assert_eq!(ui.attached(), ["build.log", "blob.bin"]);
    ui.paste_text("attached");
    ui.press("enter");
    let said = "attached: build.log: error at line 42 | blob.bin: on disk, 3 bytes";
    ui.wait_idle_with("the agent to see the files", |text| text == said);
}

/// A file can take a while to read.
#[gpui_kit::test]
fn attachments_stay_with_their_own_chat_even_read_after_switching_chats(cx: &mut TestAppContext) {
    let (_hub, mut ui, first, second) = open_two_chats_on_a_hub(cx);
    ui.paste(ClipboardItem::from(Image::from_bytes(ImageFormat::Png, png())));
    ui.wait("the image to be attached", |ui| ui.attached().len() == 1);

    ui.show_chat(&second);
    assert!(ui.attached().is_empty(), "a new chat starts with nothing attached");
    ui.show_chat(&first);
    ui.wait("the first chat's image to come back", |ui| ui.attached() == ["Pasted image.png"]);

    let pane = ui.pane().unwrap();
    let pasted = ClipboardItem::from(Image::from_bytes(ImageFormat::Png, png()));
    ui.cx.write_to_clipboard(pasted);
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            let key = window.between_frames().key_down("secondary-v", cx);
            window.between_frames().key_up(key, cx);
            pane.update(cx, |p, cx| p.activate(second.clone(), cx));
        })
        .unwrap();
    ui.frame();
    assert!(ui.attached().is_empty(), "the image read after switching isn't put in the chat showing now");
    ui.show_chat(&first);
    ui.wait("the image read after switching, in the chat it was pasted in", |ui| ui.attached().len() == 2);
    assert_eq!(ui.attached(), ["Pasted image.png", "Pasted image.png"]);
}

#[gpui_kit::test]
fn a_prompt_that_couldnt_be_sent_comes_back_to_its_own_chat(cx: &mut TestAppContext) {
    let (_hub, mut ui, first, second) = open_two_chats_on_a_hub(cx);
    let first_transcript = ui.transcript().unwrap();
    ui.show_chat(&second);
    let not_sent = |text: &str| TranscriptEvent::NotSent {
        message: "Couldn't send that: the connection to the hub was lost".to_string(),
        prompt: Prompt::carrying(
            text,
            vec![FileToSend::checked("build.log", MediaType::Text, b"error at line 42\n".to_vec()).unwrap()],
        ),
    };

    first_transcript.update(ui.cx, |_, cx| cx.emit(not_sent("why does this fail?")));
    ui.frame();
    assert!(ui.attached().is_empty(), "the chat showing gets nothing");
    assert_eq!(ui.view().error.as_deref(), Some("Couldn't send that: the connection to the hub was lost"));
    ui.show_chat(&first);
    ui.wait("the prompt back in its chat", |ui| ui.attached() == ["build.log"]);
    assert_eq!(ui.composer_text(), "why does this fail?");

    ui.show_chat(&second);
    ui.input("and this");
    let second_transcript = ui.transcript().unwrap();
    second_transcript.update(ui.cx, |_, cx| cx.emit(not_sent("look")));
    ui.wait("the prompt back", |ui| ui.composer_text() == "look\n\nand this");
    assert_eq!(ui.attached(), ["build.log"]);
}

#[gpui_kit::test]
fn clicking_a_sent_text_file_opens_the_current_contents_at_the_path_the_worker_chose(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let path = ".context/attachments/layout #1 (2).log";
    hub.on_worker_request(move |request| {
        let WorkerRequest::AttachmentWrite(write) = request else { return None };
        let written = AttachmentWritten { path: format!("{}/{path}", write.path) };
        Some(WorkerAnswer::Now(Ok(WorkerResponse::AttachmentWritten(written))))
    });
    hub.on_prompt(|mut turn| async move {
        turn.say("Seen.");
    });
    ui.attach_a_file("layout #1.log", "as sent");
    ui.press("enter");
    ui.wait_idle_with("the attached log to reach the agent", |text| text == "Seen.");
    hub.set_worktree_file(path, FileContents::Text { text: "since edited".into(), version: None });
    assert_eq!(hub.asked().count("attachment_locate"), 0, "drawing a prompt needs no path lookup");

    click_only_attachment(&mut ui);

    ui.wait("the log in the file tab", |ui| crate::all_files::shown_text(ui).as_deref() == Some("since edited"));
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()).as_deref(), Some(path));
    assert_eq!(ui.cx.opened_url(), None);
}

#[gpui_kit::test]
fn a_prompt_without_a_saved_path_doesnt_open_another_file_of_the_same_name(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let file = Attachment { id: "log".into(), name: "build.log".into(), media_type: MediaType::Text, size_bytes: 3 };
    hub.attachments().add(file.id.clone(), b"one".to_vec());
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let prompt = EventBody::UserPrompt {
        client_msg_id: None,
        prompt: Prompt::carrying(String::new(), vec![file]),
        from: PromptFrom::Person,
    };
    hub.chat(&workspace, SessionStatus::Idle, first_turn(prompt, [text("seen", "Seen."), finished_turn(3, 0.01)]));
    hub.set_worktree_file(".context/attachments/build.log", FileContents::Text { text: "two".into(), version: None });
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the recorded prompt", |ui| ui.shown("bubble/").len() == 1);

    click_only_attachment(&mut ui);

    ui.wait("why the file can't open", |ui| {
        ui.view().error.as_deref() == Some("build.log hasn't been saved in this workspace")
    });
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()), None);
}

#[gpui_kit::test]
fn a_hub_too_old_to_locate_text_attachments_is_asked_only_once_per_connection(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_scripted_attached_chat(cx);
    hub.wire().refuse(
        |request| matches!(request, ClientRequest::AttachmentLocate(_)),
        ApiError::new(ErrorCode::Unsupported, "unknown request"),
    );
    ui.attach_a_file("notes.txt", "the plan");
    ui.press("enter");
    ui.wait_idle_with("the notes to reach the agent", |text| text == "attached: notes.txt: the plan");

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
    ui.wait("the new hub to be asked", |_| hub.asked().count("attachment_locate") == 2);
}

/// The kit doesn't expose the card to tests. It's the only thing in this prompt.
fn click_only_attachment(ui: &mut Ui<'_>) {
    let [bubble] = &ui.shown("bubble/")[..] else { panic!("one prompt") };
    ui.click(bubble.clone());
}

/// A prompt's image opens over the window rather than in the chat, so nothing in the chat moves, and it shows even when
/// its prompt is at the bottom of the window.
#[gpui_kit::test]
fn a_prompts_image_opens_over_the_window_as_big_as_fits_zooms_and_a_click_or_escape_closes_it(cx: &mut TestAppContext) {
    // Wider than any window.
    let shot = sized(4000, 100, image::ImageFormat::Png);
    let size_bytes = u64::try_from(shot.len()).unwrap();
    let carried = Attachment {
        id: AttachmentId::from("shot-1"),
        name: "shot.png".into(),
        media_type: MediaType::Png,
        size_bytes,
    };
    let hub = TestHub::new();
    hub.attachments().add(carried.id.clone(), shot);
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let prompt = EventBody::UserPrompt {
        client_msg_id: None,
        prompt: Prompt::carrying("Look.".to_string(), vec![carried.clone()]),
        from: PromptFrom::Person,
    };
    hub.chat(&workspace, SessionStatus::Idle, first_turn(prompt, [text("seen", "Seen."), finished_turn(3, 0.01)]));
    let mut ui = Ui::open_on(cx, &hub);
    let thumbnail = ElementId::Name(format!("picture/attachment/{}", carried.id).into());
    // The image is forty times as wide as it's tall, and a thumbnail is guessed to be under twice its height.
    ui.wait("the image's thumbnail", |ui| {
        ui.transcript().is_some() && ui.has(thumbnail.clone()) && {
            let drawn = ui.bounds(thumbnail.clone());
            drawn.size.width > drawn.size.height * 2.0
        }
    });
    let before = ui.bounds(thumbnail.clone());

    ui.click(thumbnail.clone());

    assert!(ui.has_dialog(), "it opens over the window");
    let (dialog, opened) = (ui.bounds("opened-picture"), image(&mut ui));
    let window = ui.cx.update_window(ui.handle, |_, window, _| window.viewport_size()).unwrap();
    let clear = TITLE_BAR_HEIGHT * 2.0;
    let room =
        Bounds::new(point(TITLE_BAR_HEIGHT, TITLE_BAR_HEIGHT), size(window.width - clear, window.height - clear));
    assert_eq!(dialog, room, "the dialog is all of the window but the strips around it");
    assert_eq!(ui.bounds("surface"), dialog, "and it's all the dialog is");
    assert!(dialog.contains(&opened.origin) && dialog.contains(&opened.bottom_right()), "{opened:?} fits in it");
    assert!((opened.size.height - opened.size.width / 40.0).abs() < px(1.0), "{opened:?} keeps its shape");
    assert_eq!(ui.bounds(thumbnail.clone()), before, "nothing in the chat moves");

    // One example of the view's keys and of moving it reaching an image opened here. The file tab's tests have the
    // rest.
    ui.press("secondary-0");
    let zoomed = image(&mut ui);
    assert!(zoomed.size.width > dialog.size.width, "{zoomed:?} is at its own pixels, wider than the window");
    let from = dialog.center();
    let to = from + point(px(-40.0), px(0.0));
    ui.send(MouseDownEvent { button: MouseButton::Left, position: from, click_count: 1, ..Default::default() });
    ui.send(MouseMoveEvent { position: to, pressed_button: Some(MouseButton::Left), ..Default::default() });
    ui.send(MouseUpEvent { button: MouseButton::Left, position: to, click_count: 1, ..Default::default() });
    assert_eq!(image(&mut ui).origin, zoomed.origin + point(px(-40.0), px(0.0)), "it follows the pointer held on it");
    assert!(ui.has_dialog(), "and a drag isn't a click, so it stays open");
    ui.click("image-fit");
    assert_eq!(image(&mut ui), opened, "and the bar's switch fits it again");
    ui.press("escape");
    assert!(!ui.has_dialog(), "Escape closes it");

    ui.click(thumbnail.clone());
    ui.click("opened-picture");
    assert!(!ui.has_dialog(), "and so does a click on it");

    ui.click(thumbnail);
    ui.click_at(point(dialog.center().x, dialog.bottom() + px(10.0)));
    assert!(!ui.has_dialog(), "or around it");
}

/// The opened image inside its edge, in the window.
fn image(ui: &mut Ui<'_>) -> Bounds<Pixels> {
    let edged = ui.bounds(image_view::IMAGE_ID);
    Bounds::from_corners(
        edged.origin + point(look::EDGE, look::EDGE),
        edged.bottom_right() - point(look::EDGE, look::EDGE),
    )
}
