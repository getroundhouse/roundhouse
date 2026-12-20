#![cfg(test)]

use std::io::Cursor;

use gpui_kit::{AppContext as _, BackGesturePhase, ClipboardItem, Image, ImageFormat, TestAppContext, point, px};
use protocol::attachment::MediaType;
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use test_hub::TestHub;

use crate::support::{Phone, a_workspace};

fn screenshot() -> Image {
    let mut data = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 7, image::Rgba([30, 50, 70, 255]))
        .write_to(&mut data, image::ImageFormat::Png)
        .unwrap();
    Image::from_bytes(ImageFormat::Png, data.into_inner())
}

fn paste(phone: &mut Phone, item: impl Into<ClipboardItem>) {
    phone.cx.write_to_clipboard(item.into());
    phone.press_long("composer");
    phone.tap("Paste");
    assert!(!phone.has("Paste"));
}

fn sent_with_image(hub: &TestHub, text: &str) -> bool {
    hub.asked().last("session_submit").is_some_and(|request| {
        request["text"] == text && request["attachments"].as_array().is_some_and(|files| files.len() == 1)
    })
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
fn a_screenshot_stays_with_the_draft_and_comes_back_after_a_refused_send(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    hub.wire().refuse(
        |request| matches!(request, ClientRequest::SessionSubmit(_)),
        ApiError::new(ErrorCode::Unavailable, "couldn't send"),
    );
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let chat = phone.chat_shown().unwrap();
    let draft = || hub.session(&chat).unwrap().draft;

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
    assert_eq!(hub.attachments().count_in_session(&chat), 1);

    // On a Mac the kit reveals the remove button only under the pointer.
    let tile = phone.bounds("composer-attachments").origin + point(px(24.0), px(24.0));
    phone.cx.update_window(phone.handle, |_, window, cx| window.simulate_mouse_move(tile, cx)).unwrap();
    phone.tap_labelled("Remove");
    assert!(!phone.has("composer-attachments"));
    phone.wait("the hub to release the removed image", |_| hub.attachments().count_in_session(&chat) == 0);
    assert_eq!(draft().text, saved.text);
}

#[gpui_kit::test]
fn a_screenshot_can_steer_a_working_agent_even_without_text(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let gate = hub.hold_turn_then_say("Done.");
    phone.send("Check this.");
    phone.wait("Stop alone", |phone| phone.has("stop") && !phone.has("send"));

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
