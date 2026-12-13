#![cfg(test)]

use std::io::Cursor;

use gpui_kit::{AppContext as _, ClipboardItem, Pixels, TestAppContext, px};
use protocol::attachment::{Attachment, AttachmentBytes, MediaType, NewAttachment};
use protocol::capability::calls::Call;
use protocol::event::{ContentBlock, EventBody, LinkedImage};
use protocol::fixtures::{ApprovalRequest, approval_request, plan};
use protocol::model::{AttachmentId, MessageId, SessionStatus, ToolUseId};
use protocol::tail::BlockKind;
use test_hub::events::{finished_turn, first_turn, text, text_pointing, typed_call, user_prompt};
use test_hub::{AgentTurn, TestHub};

use crate::support::{Ui, scripted_workspace};

fn png(height: u32) -> Vec<u8> {
    let mut png = Cursor::new(Vec::new());
    let image = image::RgbaImage::from_pixel(4, height, image::Rgba([200, 30, 30, 255]));
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
}

fn emit_reply_with_shot(turn: &AgentTurn, message_id: MessageId, text: String, data: Vec<u8>) {
    let places = text.matches("](shot.png)").count();
    let attachment = Attachment {
        id: AttachmentId::from(turn.next_id("img")),
        name: "shot.png".into(),
        media_type: MediaType::Png,
        size_bytes: u64::try_from(data.len()).unwrap(),
    };
    let linked = LinkedImage { address: "shot.png".into(), attachment: attachment.clone() };
    let images = std::iter::repeat_n(linked, places).collect();
    let body = EventBody::Assistant {
        message_id: Some(message_id),
        subagent: None,
        model: None,
        blocks: vec![ContentBlock::Text { text, images }],
        first_index: None,
    };
    turn.event_with_attachments(body, vec![NewAttachment { attachment, data: AttachmentBytes::new(data) }]);
}

fn replies(ui: &mut Ui<'_>) -> Vec<Pixels> {
    ui.frame();
    let transcript = ui.transcript().unwrap();
    ui.cx.read_entity(&transcript, |t, _| {
        let points = |row: &usize| {
            t.event_at(*row).is_some_and(|event| match event.body {
                EventBody::Assistant { blocks, .. } => {
                    let draws = |text: &str| text.contains("![") || text.contains("```mermaid");
                    blocks.iter().any(|block| matches!(block, ContentBlock::Text { text, .. } if draws(text)))
                }
                _ => false,
            })
        };
        (0..t.row_count()).filter(points).filter_map(|row| t.list().row_height(row)).collect()
    })
}

/// The hub goes with the test, so it's returned to be kept.
fn replied<'a>(cx: &'a mut TestAppContext, reply: &str, kept: &[(&str, u32)]) -> (TestHub, Ui<'a>) {
    let kept: Vec<_> = kept.iter().map(|(address, height)| (*address, MediaType::Png, png(*height))).collect();
    replied_with(cx, reply, &kept)
}

fn replied_with<'a>(cx: &'a mut TestAppContext, reply: &str, kept: &[(&str, MediaType, Vec<u8>)]) -> (TestHub, Ui<'a>) {
    let hub = TestHub::new();
    let mut images = Vec::new();
    for (address, media_type, data) in kept {
        let data = data.clone();
        let sanitized: String = address
            .chars()
            .map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' { c } else { '-' })
            .collect();
        let id = AttachmentId::from(format!("kept-{sanitized}"));
        let attachment = Attachment {
            id: id.clone(),
            name: (*address).to_string(),
            media_type: *media_type,
            size_bytes: u64::try_from(data.len()).unwrap(),
        };
        let places = reply.matches(&format!("]({address})")).count();
        images.extend(std::iter::repeat_n(LinkedImage { address: (*address).to_string(), attachment }, places));
        hub.attachments().add(id, data);
    }
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let events = first_turn(user_prompt("Show me."), [text_pointing("shown", reply, images), finished_turn(3, 0.01)]);
    hub.chat(&workspace, SessionStatus::Idle, events);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the chat", |ui| ui.transcript().is_some());
    (hub, ui)
}

#[gpui_kit::test]
fn an_image_pointed_to_again_after_it_changed_shows_as_it_is_then(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    for height in [100, 300] {
        hub.queue_turn(move |turn| async move {
            let msg = MessageId::from(turn.next_id("msg"));
            emit_reply_with_shot(&turn, msg, "![The shot](shot.png)".into(), png(height));
        });
    }
    ui.paste_text("say:![The shot](shot.png)");
    ui.press("enter");
    ui.wait("the first picture", |ui| replies(ui).first().is_some_and(|height| *height >= px(100.0)));
    let first = replies(&mut ui)[0];

    ui.paste_text("say:![The shot](shot.png)");
    ui.press("enter");

    ui.wait("a second picture", |ui| replies(ui).get(1).is_some_and(|height| *height >= px(100.0)));
    let drawn = replies(&mut ui);
    assert!(drawn[1] >= px(300.0), "the second reply shows the file as it is now, not as it was: {drawn:?}");
    assert_eq!(drawn[0], first, "the first reply keeps the picture it showed");
}

#[gpui_kit::test]
fn images_one_after_another_are_each_drawn_as_tall_as_they_are(cx: &mut TestAppContext) {
    let (_hub, mut ui) =
        replied(cx, "![Before](before.png)\n![After](after.png)", &[("before.png", 100), ("after.png", 100)]);

    ui.wait("both pictures, one under the other", |ui| replies(ui).first().is_some_and(|height| *height >= px(200.0)));
}

#[gpui_kit::test]
fn a_click_on_a_replys_image_opens_it_over_the_window(cx: &mut TestAppContext) {
    let ours = "![Alone](shot.png)\n\nIt's ![among words](shot.png) here";
    let the_kits =
        "[![a link](shot.png)](https://example.com) and [in ![a link's](shot.png) words](https://example.com)";
    let reply = format!("{ours}, with {the_kits} there\n\n- ![In a list](shot.png)\n\n# ![In a heading](shot.png)");
    let (_hub, mut ui) = replied(cx, &reply, &[("shot.png", 4)]);
    ui.wait("the reply's images, from the hub", |ui| ui.shown("linked-image/").len() >= 3);

    let images = ui.shown("linked-image/");
    assert_eq!(images.len(), 3, "only the two alone and the one among words are the transcript's: {images:?}");
    for (image, what) in images.into_iter().zip(["one alone on a line", "one among words", "one in a list"]) {
        ui.click(image);
        assert!(ui.has_dialog() && ui.shown("opened-picture").len() == 1, "a click on {what} opens it");
        ui.press("escape");
        assert!(!ui.has_dialog(), "and Escape closes {what}");
    }
}

/// The fill inside the opened picture's border, even when zoom has taken the border out of sight.
fn on_the_pane(ui: &mut Ui<'_>) -> bool {
    let image = ui.bounds(image_view::IMAGE_ID).dilate(-look::EDGE);
    ui.cx
        .update_window(ui.handle, move |_, window, cx| {
            let area = image.scale(window.scale_factor());
            window
                .painted_quads()
                .iter()
                .any(|quad| quad.bounds == area && quad.background == look::colors(cx).pane.into())
        })
        .unwrap()
}

#[gpui_kit::test]
fn a_drawing_a_reply_points_to_is_drawn_as_tall_as_it_says(cx: &mut TestAppContext) {
    let drawing = br##"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="120"><rect width="60" height="120" fill="#c33"/></svg>"##;
    let (_hub, mut ui) =
        replied_with(cx, "![How it flows](flow.svg)", &[("flow.svg", MediaType::Svg, drawing.to_vec())]);

    ui.wait("the drawing", |ui| replies(ui).first().is_some_and(|height| *height >= px(120.0)));
    let drawn = replies(&mut ui)[0];
    assert!(drawn < px(200.0), "at its own size, not twice it: {drawn:?}");
    let image = ui.shown("linked-image/").remove(0);
    ui.click(image);
    assert!(ui.has_dialog() && ui.shown("opened-picture").len() == 1, "and a click opens it");
    assert!(!on_the_pane(&mut ui), "an SVG file still shows transparency");
}

#[gpui_kit::test]
fn a_diagram_in_a_reply_is_drawn_as_a_picture_that_opens(cx: &mut TestAppContext) {
    let reply =
        "How it flows:\n\n```mermaid\nflowchart TD\n  A[Ask] --> B[Decide]\n  B --> C[Build]\n```\n\nThat's all.";
    let (_hub, mut ui) = replied_with(cx, reply, &[]);

    ui.wait("the diagram", |ui| ui.shown("diagram/").len() == 1);
    let diagram = ui.shown("diagram/").remove(0);
    let tall = ui.bounds(diagram.clone()).size.height;
    assert!(tall > px(150.0), "three boxes, one under another: {tall:?}");
    ui.wait("the row grown to hold it", |ui| replies(ui).first().is_some_and(|height| *height > tall));
    assert!(ui.shown("code-block-actions").is_empty(), "drawn, not as its code");
    ui.click(diagram);
    assert!(ui.has_dialog() && ui.shown("opened-picture").len() == 1, "and a click opens it");
    assert!(on_the_pane(&mut ui), "the diagram opens on the same solid ground as the reply");
    ui.press("secondary-=");
    ui.press("secondary-=");
    assert!(on_the_pane(&mut ui), "the ground stays with it as it zooms");
    ui.press("escape");
    assert!(!ui.has_dialog(), "and Escape closes it");
}

#[gpui_kit::test]
fn a_diagram_in_a_streaming_reply_opens_as_soon_as_its_fence_closes(cx: &mut TestAppContext) {
    const OPEN: &str = "How it flows\n\n```mermaid\nflowchart TD\n  A[Ask] --> B[Decide]\n  B --> C[Build]\n``";
    let (hub, mut ui) = scripted_workspace(cx);
    let (close, more, finish) = (hub.gate(), hub.gate(), hub.gate());
    let gates = (close.clone(), more.clone(), finish.clone());
    hub.queue_turn(move |mut turn| {
        let (close, more, finish) = gates.clone();
        async move {
            let msg = MessageId::from(turn.next_id("msg"));
            turn.stream_block_start(&msg, 0, BlockKind::Text, None);
            turn.stream_text(&msg, 0, OPEN);
            assert!(turn.wait(&close).await);
            turn.stream_text(&msg, 0, "`");
            assert!(turn.wait(&more).await);
            let image = AttachmentBytes::new(png(4)).to_base64();
            let after = format!("\n\n![After](data:image/png;base64,{image})");
            turn.stream_text(&msg, 0, &after);
            assert!(turn.wait(&finish).await);
            turn.event(text(msg.as_str(), &format!("{OPEN}`{after}")));
        }
    });
    ui.paste_text("Show me.");
    ui.press("enter");
    ui.wait("the open block", |ui| ui.shown("code-block-actions").len() == 1);
    assert!(ui.shown("diagram/").is_empty());

    close.open();
    ui.wait("the diagram before another word arrives", |ui| ui.shown("diagram/").len() == 1);
    assert!(ui.shown("code-block-actions").is_empty());
    let diagram = ui.shown("diagram/").remove(0);
    let height = ui.bounds(diagram.clone()).size.height;
    let transcript = ui.transcript().unwrap();
    ui.wait("the last row to fit the diagram", |ui| {
        ui.cx.read_entity(&transcript, |t, _| t.list().row_height(t.row_count()).is_some_and(|h| h > height))
    });
    ui.click(diagram.clone());
    assert!(ui.has_dialog() && ui.shown("opened-picture").len() == 1);
    ui.press("escape");

    more.open();
    ui.wait("the embedded picture in the same block", |ui| ui.shown("linked-image/").len() == 1);
    assert_eq!(ui.shown("diagram/"), std::slice::from_ref(&diagram));
    finish.open();
    ui.wait_idle_with("the recorded reply", |text| text.contains("![After]"));
    assert_eq!(ui.shown("diagram/"), [diagram]);
    assert_eq!(ui.shown("linked-image/").len(), 1);
}

#[gpui_kit::test]
fn a_diagram_that_cant_be_drawn_is_its_code_with_why_under_it(cx: &mut TestAppContext) {
    let reply = "How it flows:\n\n```mermaid\nflowchart TD\n  A[Ask --> B\n```";
    let (_hub, mut ui) = replied_with(cx, reply, &[]);

    ui.wait("its code", |ui| ui.shown("code-block-actions").len() == 1);
    assert_eq!(ui.shown("diagram/").len(), 1, "taken as a diagram, and drawn as its code");
    assert!(ui.shown("opened-picture").is_empty());
    let why = ui.label("diagram-not-drawn");
    assert_eq!(why.as_deref(), Some("Not drawn: Line 2: Unterminated node label (missing `]`)"), "a line under it");

    let diagram = ui.shown("diagram/").remove(0);
    ui.click(diagram);
    ui.press("secondary-a");
    ui.cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
    ui.press("secondary-c");
    let copied = ui.cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
    assert!(copied.contains("A[Ask --> B") && !copied.contains("Not drawn"), "a copy has its code alone: {copied}");
    let says = |ui: &Ui<'_>| ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.find_says());
    crate::finding::find(&mut ui, "Ask --> B");
    ui.wait("its code found", |ui| says(ui).as_deref() == Some("1 of 1"));
    ui.press("escape");
    crate::finding::find(&mut ui, "Unterminated");
    ui.wait("not why", |ui| says(ui).is_some_and(|says| says.contains("No matches")));
}

#[gpui_kit::test]
fn a_diagram_in_a_plan_to_approve_is_drawn(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let planned = "1. Ask.\n\n```mermaid\nflowchart TD\n  A[Ask] --> B[Build]\n```";
    let asked =
        ApprovalRequest { tool_use_id: Some(ToolUseId::from("toolu-1")), ..approval_request("ask-1", plan(planned)) };
    let events = first_turn(user_prompt("Plan it."), [typed_call("msg-1", "toolu-1", Call::Plan), asked.into()]);
    hub.chat(&workspace, SessionStatus::WaitingApproval, events);
    let mut ui = Ui::open_on(cx, &hub);

    ui.wait("the plan's diagram", |ui| ui.shown("diagram/").len() == 1);
}

#[gpui_kit::test]
fn an_image_thats_a_link_is_still_drawn_as_tall_as_it_is(cx: &mut TestAppContext) {
    let (_hub, mut ui) = replied(cx, "[![A link](shot.png)](https://example.com)", &[("shot.png", 100)]);

    ui.wait("the picture", |ui| replies(ui).first().is_some_and(|height| *height >= px(100.0)));
    assert!(ui.shown("linked-image/").is_empty(), "and it isn't the transcript's to open");
}

#[gpui_kit::test]
fn an_image_alone_in_bold_is_drawn_as_tall_as_it_is_and_is_the_transcripts_to_open(cx: &mut TestAppContext) {
    let (_hub, mut ui) = replied(cx, "**![In bold](shot.png)**", &[("shot.png", 100)]);

    ui.wait("the picture", |ui| replies(ui).first().is_some_and(|height| *height >= px(100.0)));
    assert_eq!(ui.shown("linked-image/").len(), 1, "and it's the transcript's to open");
}

/// A reply over 4 KB is parsed on another thread, with what draws its images, so it's only as long as that needs.
#[gpui_kit::test]
fn a_click_on_a_long_replys_image_opens_it_over_the_window(cx: &mut TestAppContext) {
    let reply = format!("{}Junctions last\n\n![Alone](shot.png)", "Timetables, sidings and points. ".repeat(140));
    assert!(reply.len() > 4 * 1024, "parsed on another thread: {} bytes", reply.len());
    let (_hub, mut ui) = replied(cx, &reply, &[("shot.png", 4)]);
    ui.wait("the reply's image, from the hub", |ui| ui.shown("linked-image/").len() == 1);

    let image = ui.shown("linked-image/").remove(0);
    ui.click(image);

    assert!(ui.has_dialog() && ui.shown("opened-picture").len() == 1, "a click on it opens it");
}

#[gpui_kit::test]
fn a_replys_images_open_once_its_recorded_after_its_written(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    // A reply that goes on until the test has seen how it's drawn while it's written.
    let done = hub.gate();
    let hold = done.clone();
    hub.queue_turn(move |mut turn| {
        let hold = hold.clone();
        async move {
            let msg = MessageId::from(turn.next_id("msg"));
            turn.stream_block_start(&msg, 0, BlockKind::Text, None);
            let mut full = String::new();
            for i in 0..=3 {
                let chunk = format!("![The shot](shot.png) after{i} ");
                turn.stream_text(&msg, 0, &chunk);
                full.push_str(&chunk);
            }
            assert!(turn.wait(&hold).await);
            emit_reply_with_shot(&turn, msg, full, png(4));
        }
    });
    ui.paste_text("write with images");
    ui.press("enter");

    ui.wait("the reply being written", |ui| {
        ui.transcript().is_some_and(|t| ui.cx.read_entity(&t, |t, _| t.streaming_text().contains("after3")))
    });
    assert!(ui.shown("linked-image/").is_empty(), "the hub hasn't sent the workspace picture yet");
    done.open();
    ui.wait_idle_with("the turn to finish", |text| text.contains("after3"));
    let images = ui.assistant_text().matches("](shot.png)").count();
    ui.wait("the reply's images, from the hub", |ui| ui.shown("linked-image/").len() == images);
    let first = ui.shown("linked-image/").remove(0);
    ui.click(first);
    assert!(ui.has_dialog() && ui.shown("opened-picture").len() == 1, "and a click on one opens it");
}
