#![cfg(test)]

use std::io::Cursor;

use client_ui::COPIES_IMAGES;
use desktop_scenes::support::MENU;
use gpui_kit::{AppContext as _, ClipboardEntry, ClipboardItem, ElementId, Image, ImageFormat, TestAppContext};
use protocol::attachment::{AttachmentBytes, MediaType};
use protocol::model::FileContents;
use test_hub::TestHub;

use crate::reply_images::{png, replied_with};
use crate::support::Ui;

const PHOTO: &str = "shots/home.jpg";

fn jpeg() -> Vec<u8> {
    let mut jpeg = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 40, image::Rgb([200, 30, 30]))
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)
        .unwrap();
    jpeg.into_inner()
}

fn copied_image(ui: &Ui<'_>) -> Option<Image> {
    let item = ui.cx.read_from_clipboard()?;
    item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::Image(image) => Some(image.clone()),
        ClipboardEntry::String(_) | ClipboardEntry::ExternalPaths(_) => None,
    })
}

fn offered(after_copying: &[&'static str]) -> Vec<&'static str> {
    COPIES_IMAGES.then_some("Copy image").into_iter().chain(after_copying.iter().copied()).collect()
}

/// Checks the size of what the open menu copies, where it copies.
///
/// Clears the clipboard first, so an earlier copy can't be taken for this one.
fn copies_an_image(ui: &mut Ui<'_>, size: (u32, u32)) {
    if !COPIES_IMAGES {
        return ui.press("escape");
    }
    ui.cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
    ui.click_menu_item("Copy image");
    ui.wait("the image on the clipboard", |ui| copied_image(ui).is_some());
    let copied = copied_image(ui).unwrap();
    assert_eq!(copied.format(), ImageFormat::Png, "which every app pastes");
    let image = image::load_from_memory_with_format(copied.bytes(), image::ImageFormat::Png).unwrap();
    assert_eq!((image.width(), image.height()), size);
}

fn with_a_photo(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, ElementId) {
    let (hub, mut ui) = replied_with(cx, &format!("![Home]({PHOTO})"), &[(PHOTO, MediaType::Jpeg, jpeg())]);
    let now = FileContents::Image { media_type: MediaType::Png, data: AttachmentBytes::new(png(9)), version: None };
    hub.set_worktree_file(PHOTO, now);
    ui.wait("the photo", |ui| ui.shown("linked-image/").len() == 1);
    let photo = ui.shown("linked-image/").remove(0);
    (hub, ui, photo)
}

#[gpui_kit::test]
fn a_replys_image_is_copied_saved_and_found_from_its_menu_and_from_the_same_one_enlarged(cx: &mut TestAppContext) {
    let (_hub, mut ui, photo) = with_a_photo(cx);

    for enlarged in [false, true] {
        let image: ElementId = if enlarged { "opened-image".into() } else { photo.clone() };
        if enlarged {
            ui.click(photo.clone());
        }
        ui.right_click(image.clone());
        assert_eq!(ui.labels_in(MENU), offered(&["Save image as…", "Open file", "Copy path"]), "{enlarged}");
        copies_an_image(&mut ui, (8, 40));

        let folder = tempfile::tempdir().unwrap();
        let saved = folder.path().join("home.jpg");
        ui.right_click(image.clone());
        ui.click_menu_item("Save image as…");
        ui.cx.simulate_new_path_selection(|_| Some(saved.clone()));
        ui.wait("the file", |_| std::fs::read(&saved).is_ok_and(|bytes| bytes == jpeg()));

        ui.right_click(image.clone());
        ui.click_menu_item("Copy path");
        assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(PHOTO));
        assert_eq!(ui.has_dialog(), enlarged, "none of them closes it, or opens it");
    }

    ui.right_click("opened-image");
    ui.click_menu_item("Open file");
    ui.wait("the file, in its tab", |ui| {
        let pane = ui.pane().unwrap();
        ui.cx.read_entity(&pane, |pane, _| pane.file_tab()).as_deref() == Some(PHOTO)
    });
    assert!(!ui.has_dialog(), "the picture over it goes");
}

#[gpui_kit::test]
fn a_save_that_fails_says_why(cx: &mut TestAppContext) {
    let (_hub, mut ui, photo) = with_a_photo(cx);
    let folder = tempfile::tempdir().unwrap();

    ui.right_click(photo);
    ui.click_menu_item("Save image as…");
    ui.cx.simulate_new_path_selection(|_| Some(folder.path().join("gone/home.jpg")));

    ui.wait("what went wrong", Ui::has_dialog);
    let (title, why) = ui.asked().unwrap();
    assert_eq!(title, "Couldn’t save the image");
    assert!(!why.is_empty());
}

#[gpui_kit::test]
fn a_diagram_is_copied_on_the_ground_its_drawn_for_or_as_its_mermaid(cx: &mut TestAppContext) {
    let mermaid = "flowchart TD\n  A[Ask] --> B[Decide]";
    let (_hub, mut ui) = replied_with(cx, &format!("```mermaid\n{mermaid}\n```"), &[]);
    ui.wait("the diagram", |ui| ui.shown("diagram/").len() == 1);
    let diagram = ui.shown("diagram/").remove(0);

    ui.right_click(diagram.clone());
    assert_eq!(ui.labels_in(MENU), offered(&["Save image as…", "Copy Mermaid"]));
    let folder = tempfile::tempdir().unwrap();
    let saved = folder.path().join("diagram.png");
    ui.click_menu_item("Save image as…");
    ui.cx.simulate_new_path_selection(|_| Some(saved.clone()));
    ui.wait("the file, as a PNG", |_| image::open(&saved).is_ok());
    let image = image::open(&saved).unwrap().into_rgba8();
    assert!(image.pixels().all(|pixel| pixel.0[3] == 255), "its light text would be lost on a white page");
    ui.right_click(diagram.clone());
    copies_an_image(&mut ui, image.dimensions());

    ui.right_click(diagram);
    ui.click_menu_item("Copy Mermaid");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(mermaid));
}

#[gpui_kit::test]
fn an_image_is_copied_from_the_draft_its_attached_to_or_removed_and_from_the_prompt_once_sent(cx: &mut TestAppContext) {
    let (_hub, mut ui) = crate::support::scripted_workspace(cx);
    let pasted = |ui: &mut Ui<'_>| {
        ui.paste(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, png(30))));
        ui.wait("the image, attached", |ui| ui.shown("attached-").len() == 1);
        ui.shown("attached-").remove(0)
    };

    let attached = pasted(&mut ui);
    ui.right_click(attached.clone());
    assert_eq!(ui.labels_in(MENU), offered(&["Save image as…", "Remove"]));
    copies_an_image(&mut ui, (4, 30));
    ui.right_click(attached);
    ui.click_menu_item("Remove");
    assert!(ui.attached().is_empty());

    pasted(&mut ui);
    ui.paste_text("say:Seen.");
    ui.press("enter");
    ui.wait("the image in the prompt", |ui| ui.shown("picture/").len() == 1);
    let sent = ui.shown("picture/").remove(0);
    ui.right_click(sent);
    assert_eq!(ui.labels_in(MENU), offered(&["Save image as…"]));
}
