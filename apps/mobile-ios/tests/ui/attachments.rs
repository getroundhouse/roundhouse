#![cfg(test)]

use std::io::Cursor;

use gpui_kit::base::input::PasteItem;
use gpui_kit::{BackGesturePhase, ClipboardItem, Image, ImageFormat, Task, TestAppContext};
use mobile::PhotoSource;
use protocol::attachment::{MAX_PER_PROMPT, MediaType};
use protocol::client::ClientRequest;
use protocol::client::prompts::{PromptRefusal, Saved};
use test_hub::{SUBMIT, TestHub};

use crate::support::{Phone, a_workspace};

fn screenshot() -> Image {
    let mut data = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 7, image::Rgba([30, 50, 70, 255]))
        .write_to(&mut data, image::ImageFormat::Png)
        .unwrap();
    Image::from_bytes(ImageFormat::Png, data.into_inner())
}

fn photo() -> Image {
    let mut data = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(7, 4, image::Rgb([110, 20, 200]))
        .write_to(&mut data, image::ImageFormat::Jpeg)
        .unwrap();
    Image::from_bytes(ImageFormat::Jpeg, data.into_inner())
}

fn paste(phone: &mut Phone, item: impl Into<ClipboardItem>) {
    phone.cx.write_to_clipboard(item.into());
    phone.press_long("input-state");
    phone.tap("Paste");
    assert!(!phone.has("Paste"));
}

fn sent_with_image(hub: &TestHub, text: &str) -> bool {
    hub.asked().submitted().is_some_and(|prompt| prompt.text == text && prompt.files.len() == 1)
}

#[gpui_kit::test]
fn the_camera_and_library_add_photos_in_order_to_the_same_prompt(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    hub.on_prompt(|mut turn| async move {
        assert_eq!(turn.prompt.text, "Compare these");
        let [camera, first, second] = &turn.prompt.files[..] else { panic!("expected three photos") };
        assert_eq!(turn.attachment_bytes(&camera.path).unwrap(), photo().bytes);
        assert_eq!(turn.attachment_bytes(&first.path).unwrap(), screenshot().bytes);
        assert_eq!(turn.attachment_bytes(&second.path).unwrap(), photo().bytes);
        turn.say("Got all three.");
    });
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.type_into("composer", "Compare these");
    phone.cx.update(|cx| {
        mobile::supply_photos(cx, |source, limit| match source {
            PhotoSource::Camera => Task::ready(Ok(vec![photo()])),
            PhotoSource::Library => {
                assert_eq!(limit, MAX_PER_PROMPT - 1);
                Task::ready(Ok(vec![screenshot(), photo()]))
            }
        });
    });

    phone.tap("composer-menu");
    phone.choose("Take Photo");
    assert!(phone.has_control("Remove Photo.jpg"));
    phone.tap("composer-menu");
    phone.choose("Choose Photos");
    assert!(phone.has_control("Remove Photo.png"));
    phone.tap("send");

    phone.wait("all three photos to reach the agent", |phone| phone.assistant_text().contains("Got all three."));
}

#[gpui_kit::test]
fn cancelling_or_refusing_camera_access_leaves_the_draft_alone(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.type_into("composer", "Keep this");
    paste(&mut phone, screenshot());
    let chat = phone.chat_shown().unwrap();
    let desktop = hub.connect("desktop").unwrap();
    let draft = || test_hub::composer_draft(&desktop, &chat).draft;
    phone.wait("the first attachment", |_| draft().files.len() == 1);
    let saved = draft();
    phone.cx.update(|cx| {
        mobile::supply_photos(cx, |source, _| match source {
            PhotoSource::Library => Task::ready(Ok(vec![])),
            PhotoSource::Camera => Task::ready(Err("Camera access denied")),
        });
    });

    phone.tap("composer-menu");
    phone.choose("Choose Photos");
    assert_eq!(phone.chat_says(), None);
    phone.tap("composer-menu");
    phone.choose("Take Photo");

    assert_eq!(phone.chat_says().as_deref(), Some("Camera access denied"));
    assert_eq!(phone.typed(), "Keep this");
    assert!(phone.has_control("Remove Pasted image.png"));
    assert_eq!(draft(), saved);
}

#[gpui_kit::test]
fn photos_still_loading_hold_the_prompt_and_switching_chats_cancels_them(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let first = phone.chat_shown().unwrap();
    phone.type_into("composer", "Wait for the picture");
    let (give, take) = flume::bounded(1);
    let take = std::cell::Cell::new(Some(take));
    let executor = phone.cx.foreground_executor().clone();
    phone.cx.update(|cx| {
        mobile::supply_photos(cx, move |_, _| {
            let take = take.take().unwrap();
            executor.spawn(async move { take.recv_async().await.unwrap() })
        });
    });

    phone.tap("composer-menu");
    phone.choose("Choose Photos");
    phone.tap("send");
    assert_eq!(phone.typed(), "Wait for the picture");
    phone.tap("chats");
    phone.choose("New chat");
    phone.wait("a different chat", |phone| phone.chat_shown().is_some_and(|chat| chat != first));
    phone.frame();

    assert!(give.send(Ok(vec![photo()])).is_err());
    assert!(!phone.has("composer-attachments"));
}

#[gpui_kit::test]
fn a_pasted_screenshot_can_go_to_the_agent_on_its_own(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    hub.on_prompt(|mut turn| async move {
        let [file] = &turn.prompt.files[..] else { panic!("expected one screenshot") };
        assert!(turn.prompt.text.is_empty());
        assert_eq!(file.attachment.media_type, MediaType::Png);
        let bytes = turn.attachment_bytes(&file.path).unwrap();
        assert_eq!(bytes, screenshot().bytes);
        turn.say("Got the screenshot.");
    });
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);

    paste(&mut phone, screenshot());
    assert!(phone.has("composer-attachments"));
    assert!(phone.typed().is_empty());
    phone.tap("send");

    phone.wait("the agent to see the image", |phone| phone.assistant_text().contains("Got the screenshot."));
    assert!(!phone.has("composer-attachments"));
}

#[gpui_kit::test]
fn both_paste_commands_add_all_the_photos_in_order_and_keep_the_caption(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    hub.on_prompt(|mut turn| async move {
        assert_eq!(turn.prompt.text, "Compare these");
        assert_eq!(turn.prompt.files.len(), 4);
        let expected = [photo(), screenshot(), screenshot(), photo()];
        for (file, image) in turn.prompt.files.iter().zip(expected) {
            assert_eq!(turn.attachment_bytes(&file.path).unwrap(), image.bytes);
        }
        turn.say("Got all four.");
    });
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.tap("composer");
    phone.cx.dispatch_action(phone.handle, PasteItem(ClipboardItem::new_string("Compare these".into())));
    phone.frame();
    let pair = |first: Image, second: Image| ClipboardItem {
        entries: vec![first.into(), second.into(), String::from("Alternate text").into()],
    };

    paste(&mut phone, pair(photo(), screenshot()));
    assert!(phone.has("composer-attachments"));
    phone.cx.dispatch_action(phone.handle, PasteItem(pair(screenshot(), photo())));
    phone.frame();
    assert_eq!(phone.typed(), "Compare these");
    phone.tap("send");

    phone.wait("all four images to reach the agent", |phone| phone.assistant_text().contains("Got all four."));
}

#[gpui_kit::test]
fn a_failed_paste_can_be_inspected_and_dismissed_without_changing_the_draft(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    paste(&mut phone, ClipboardItem::new_string("Keep this".into()));
    paste(&mut phone, Image::from_bytes(ImageFormat::Png, vec![]));

    assert!(phone.chat_says().is_none());
    phone.tap_labelled("Pasted image.png wasn’t attached. Empty file");
    assert!(phone.has("attachment-error-reason"));
    phone.tap("input-state");
    phone.tap_labelled("Dismiss error for Pasted image.png");
    assert!(!phone.has("composer-attachments"));
    assert_eq!(phone.typed(), "Keep this");
}

#[gpui_kit::test]
fn pasting_more_photos_than_fit_keeps_the_first_ones_and_reports_the_limit(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let chat = phone.chat_shown().unwrap();
    paste(&mut phone, screenshot());

    paste(&mut phone, ClipboardItem { entries: vec![photo().into(); MAX_PER_PROMPT] });

    assert!(phone.chat_says().is_none());
    phone.tap_labelled("Pasted image.jpg wasn’t attached. Limit of 10 files");
    assert!(phone.has("attachment-error-reason"));
    phone.tap("input-state");
    phone.tap_labelled("Dismiss error for Pasted image.jpg");
    let desktop = hub.connect("desktop").unwrap();
    let draft = || test_hub::composer_draft(&desktop, &chat).draft;
    phone.wait("a full draft", |_| draft().files.len() == MAX_PER_PROMPT);
    let files = draft().files;
    assert_eq!(files[0].media_type, MediaType::Png);
    assert!(files[1..].iter().all(|file| file.media_type == MediaType::Jpeg));

    // A zero selection limit would let the system picker offer unlimited photos.
    phone.cx.update(|cx| mobile::supply_photos(cx, |_, _| panic!("the draft is full")));
    phone.tap("composer-menu");
    phone.choose("Choose Photos");
    assert_eq!(phone.chat_says().as_deref(), Some("a prompt can carry at most 10 files"));
}

#[gpui_kit::test]
fn a_screenshot_stays_with_the_draft_and_comes_back_after_a_refused_send(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let refused: Result<Saved, _> = Err(PromptRefusal::Other("The chat can't take this.".into()));
    hub.wire().respond_seven(SUBMIT, refused);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let chat = phone.chat_shown().unwrap();
    let desktop = hub.connect("desktop").unwrap();
    let draft = || test_hub::composer_draft(&desktop, &chat).draft;

    paste(&mut phone, ClipboardItem::new_string("What changed?".into()));
    assert_eq!(phone.typed(), "What changed?");
    let mut copied = ClipboardItem::from(screenshot());
    copied.entries.push("An alternate text representation".to_string().into());
    paste(&mut phone, copied);
    assert_eq!(phone.typed(), "What changed?");
    phone.wait("the hub to keep the screenshot", |_| draft().files.len() == 1);
    let saved = draft();
    assert_eq!(saved.text, "What changed?");
    assert_eq!(saved.files[0].name, "Pasted image.png");
    assert!(phone.swipe_back(BackGesturePhase::Committed));
    phone.tap("drawer-back");
    phone.open_chat(&workspace);
    phone.wait("the screenshot to come back", |phone| phone.has("composer-attachments"));
    phone.tap("send");

    phone.wait("the refused prompt", |phone| {
        phone.chat_says().is_some() && phone.typed() == saved.text && phone.has("composer-attachments")
    });
    phone.wait("the hub to have the same draft again", |_| draft() == saved);
    assert_eq!(hub.attachments().count_in_chat(&chat), 1);

    phone.tap_labelled("Remove Pasted image.png");
    assert!(!phone.has("composer-attachments"));
    phone.wait("the hub to release the removed image", |_| hub.attachments().count_in_chat(&chat) == 0);
    assert_eq!(draft().text, saved.text);
}

#[gpui_kit::test]
fn a_screenshot_can_steer_a_working_agent_even_without_text(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let gate = hub.hold_turn_then_say("Done.");
    phone.start_working("Check this.");

    paste(&mut phone, screenshot());
    assert!(phone.has("send") && phone.has("stop"));
    phone.tap("send");
    phone.wait("the image with no words", |_| sent_with_image(&hub, ""));
    assert!(!phone.has("send") && phone.has("stop"));
    gate.open();
}

#[gpui_kit::test]
fn reopening_a_chat_during_upload_waits_for_the_image_before_sending(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let adding = hub.wire().hold(|request| matches!(request, ClientRequest::AttachmentAdd(_)));
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let first = phone.chat_shown().unwrap();

    paste(&mut phone, screenshot());
    phone.wait("the upload to start", |_| adding.held() > 0);
    hub.advance_clock(1000);
    phone.tap("chats");
    phone.choose("New chat");
    phone.wait("the other chat", |phone| phone.chat_shown().is_some_and(|id| id != first));
    assert!(!phone.has("composer-attachments"));

    phone.tap("chats");
    phone.choose("Untitled");
    phone.wait("the chat with the upload", |phone| phone.chat_shown().as_ref() == Some(&first));
    phone.type_into("composer", "Check this");
    phone.tap("send");
    assert_eq!(phone.typed(), "Check this");
    adding.let_go();
    phone.wait("the screenshot to appear", |phone| phone.has("composer-attachments"));
    phone.tap("send");
    phone.wait("the text and the screenshot together", |_| sent_with_image(&hub, "Check this"));
    phone.wait("the agent's answer", |phone| phone.assistant_text().contains("echo: Check this"));
}
