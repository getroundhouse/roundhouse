use gpui_kit::{ClipboardItem, Image, ImageFormat, SharedString, TestAppContext};

use super::support::{hearing, hold_option_space, let_go, live, open_accepting, ready, say};
use crate::queue::{at_work, queued};
use crate::support::Ui;

pub(super) fn edit_first(ui: &mut Ui) {
    let id = &queued(ui)[0].client_msg_id;
    ui.hover(SharedString::from(format!("queued-{id}")));
    ui.click(SharedString::from(format!("edit-queued-{id}")));
    ui.wait("the queue editor", |ui| ui.visible("save-queued-edit"));
}

#[gpui_kit::test]
fn editing_a_queued_prompt_waits_for_the_last_words_without_changing_the_chat_draft(cx: &mut TestAppContext) {
    let (_hub, mut ui, done) = at_work(cx);
    let engine = ready(&mut ui);
    ui.input("Check");
    ui.press("secondary-enter");
    ui.wait("the prompt in the queue", |ui| queued(ui).len() == 1);
    ui.input("Keep my draft");
    let id = &queued(&ui)[0].client_msg_id;
    edit_first(&mut ui);
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");
    hearing(&mut ui, "in");
    ui.press("escape");
    assert!(live(&mut ui).is_none(), "Escape cancels the recording");
    let_go(&mut ui);
    assert!(!ui.has(SharedString::from(format!("queued-{id}"))), "Escape leaves the edit open");
    ui.press("secondary-a");
    ui.input("Please");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");
    hearing(&mut ui, "in");
    ui.press("enter");
    let_go(&mut ui);
    ui.wait_for_queued_text("Please Fix the test. In hub.");
    assert_eq!(ui.composer_text(), "Keep my draft");
    done.open();
}

#[gpui_kit::test]
fn the_latest_words_stay_in_view_when_the_edit_is_taller_than_the_queue(cx: &mut TestAppContext) {
    long_edit(cx, false);
}

#[gpui_kit::test]
fn files_leave_room_for_the_latest_words_and_actions_in_a_long_edit(cx: &mut TestAppContext) {
    long_edit(cx, true);
}

fn long_edit(cx: &mut TestAppContext, with_files: bool) {
    let (_hub, mut ui, done) = at_work(cx);
    let engine = ready(&mut ui);
    if with_files {
        ui.paste(ClipboardItem::from(Image::from_bytes(ImageFormat::Png, crate::attachments::png())));
        ui.wait("a file on the first prompt", |ui| ui.attached().len() == 1);
    }
    for (i, text) in ["Check", "Do this later", "Then run tests"].into_iter().enumerate() {
        ui.input(text);
        ui.press("secondary-enter");
        ui.wait("the prompt in the queue", |ui| queued(ui).len() > i);
    }
    edit_first(&mut ui);
    ui.press("secondary-a");
    ui.paste_text("one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the flaky test in hub");
    hearing(&mut ui, "fix");
    assert!(!ui.has("save-queued-edit"), "recording replaces the edit actions");
    assert!(ui.visible(dictation_ui::STOP) && ui.visible(dictation_ui::CANCEL));
    let words = ui.bounds(dictation_ui::LIVE_LINE);
    let rows = ui.bounds("queue-rows");
    assert!(words.top() >= rows.top() && words.bottom() <= rows.bottom(), "{words:?} outside {rows:?}");
    assert!(ui.bounds(dictation_ui::STOP).bottom() <= rows.bottom());
    ui.click(dictation_ui::STOP);
    let_go(&mut ui);
    ui.wait("Save to return after the final words", |ui| ui.visible("save-queued-edit"));
    assert!(ui.bounds("save-queued-edit").bottom() <= rows.bottom());
    assert_eq!(queued(&ui)[0].preview, "Check", "stopping must not save the edit");
    done.open();
}

#[gpui_kit::test]
fn changing_chats_ends_queue_dictation_and_keeps_the_edit_in_its_chat(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = open_accepting(cx, test_hub::Turn::Working);
    let first = ui.active_chat();
    let engine = ready(&mut ui);
    ui.input("Check");
    ui.press("secondary-enter");
    ui.wait("the prompt in the queue", |ui| queued(ui).len() == 1);
    edit_first(&mut ui);
    ui.press("secondary-a");
    ui.input("Please");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");
    hearing(&mut ui, "in");

    ui.pick_item("new-tab", "New chat");
    ui.wait("the new chat to show", |ui| ui.active_chat() != first);
    let_go(&mut ui);
    assert_eq!(ui.composer_text(), "");
    ui.show_chat(&first);
    ui.wait("the prompt in the queue", |ui| queued(ui).len() == 1);
    assert!(live(&mut ui).is_none());
    let id = &queued(&ui)[0].client_msg_id;
    ui.click(SharedString::from(format!("queued-editing-{id}")));
    ui.press("enter");
    ui.wait_for_queued_text("Please Fix the test.");
}
