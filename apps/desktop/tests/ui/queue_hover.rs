//! A row can arrive under a pointer that hasn't moved, or lose the hover to a key press while the pointer is on it.

#![cfg(test)]

use gpui_kit::{ElementId, TestAppContext};

use crate::queue::{at_work, id, queued};
use crate::support::Ui;

/// Whether `id` is hidden, or shows no further left than `left`, where it has its own room beside the text.
fn clear_of_the_text(ui: &mut Ui, id: &ElementId, left: gpui_kit::Pixels) -> bool {
    !ui.visible(id.clone()) || ui.bounds(id.clone()).left() >= left
}

#[gpui_kit::test]
fn a_queued_rows_buttons_and_model_stay_clear_of_its_text_until_the_pointer_moves(cx: &mut TestAppContext) {
    let (_hub, mut ui, done) = at_work(cx);
    for count in 1..=2 {
        ui.paste_text(&"Review the attached image. ".repeat(12));
        ui.press("secondary-enter");
        ui.wait("the prompt to be queued", |ui| queued(ui).len() == count);
    }
    let (first, second) = (queued(&ui)[0].clone(), queued(&ui)[1].clone());
    let edit = |prompt| id("edit-queued", prompt);
    ui.hover(id("queued", &second));
    let buttons_left = ui.bounds(edit(&second)).left();

    crate::queue::open_edit(&mut ui, &second);
    ui.click("cancel-queued-edit");
    assert!(clear_of_the_text(&mut ui, &edit(&second), buttons_left), "Cancel leaves the pointer on the row");
    ui.hover(id("queued", &second));
    assert!(ui.visible(edit(&second)), "they show once the pointer moves");
    assert_eq!(ui.bounds(edit(&second)).left(), buttons_left);

    ui.click(id("remove-queued", &second));
    ui.wait("the first to take its place", |ui| queued(ui).len() == 1);
    assert!(clear_of_the_text(&mut ui, &edit(&first), buttons_left), "the first row is under the pointer now");

    ui.choose_model("model-picker", "Sonnet");
    let model = id("queued-model", &first);
    ui.wait("the model the prompt was queued with", |ui| ui.visible(model.clone()));
    let model_left = ui.bounds(model.clone()).left();
    ui.click("composer");
    ui.hover(id("queued", &first));
    assert!(!ui.visible(model.clone()), "the buttons take the model's place");
    ui.input("Typed with the pointer on the row");
    assert!(clear_of_the_text(&mut ui, &model, model_left), "a key press ends the hover");
    done.open();
}
