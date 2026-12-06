use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Focusable as _, TestAppContext};

use spec_link::spec;

use super::support::{hear, hearing, hold_option_space, let_go, live, ready};
use crate::support::{Stack, Ui};

#[spec_link::spec(
    "diff/comments.md",
    "you-can-dictate-a-comment-as-you-dictate-a-prompt-by-holding-space-or-option-space-while-it-has-focus"
)]
#[gpui_kit::test]
fn a_comment_can_be_dictated_cancelled_and_saved_with_its_last_words(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    let workspace = ui.new_workspace();
    let engine = ready(&mut ui);
    std::fs::write(ui.worktree(&workspace).join("signals.txt"), "one\ntwo\n").unwrap();
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "signals.txt");
    ui.start_comment(&diff, "signals.txt", 2);
    ui.input("Please");
    hold_option_space(&mut ui);
    let audio = engine.saying("fix the test. / in hub");
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");
    assert_eq!(engine.last_hints().words(), ["signals"], "the file it's on");
    assert!(!ui.has("save-comment") && !ui.has("cancel-comment"));

    ui.click(dictation_ui::CANCEL);
    let_go(&mut ui);
    assert_eq!(ui.cx.read_entity(&diff.file, |f, cx| f.writing(cx).unwrap().text), "Please");
    assert!(ui.has("save-comment"));
    hold_option_space(&mut ui);
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");
    ui.press("enter");

    ui.wait("a comment with its final sentence", |ui| {
        ui.comments(&diff).iter().any(|c| c.text == "Please Fix the test. In hub.")
    });
    assert!(live(&mut ui).is_none());
}

/// The words being dictated show on a separate line in the box, and the recording controls in place of its
/// buttons, with nothing more typed in its field, and the box grows with them.
#[gpui_kit::test]
#[spec("diff/lines.md", "a-comment-and-the-box-a-comment-is-written-in-are-as-tall-as-what-s-in-them-in-whole-lines")]
fn a_comment_s_box_grows_with_the_words_being_dictated_and_stays_above_the_line_below(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    let workspace = ui.new_workspace();
    let engine = ready(&mut ui);
    std::fs::write(ui.worktree(&workspace).join("a.txt"), "one\ntwo\nthree\n").unwrap();
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    ui.input("Could we keep the status visible?");
    let below = |ui: &mut Ui<'_>| ui.bounds("add-comment-new-3").top();
    let (field, band) = (ui.bounds("comment-draft"), ui.bounds("comment-draft-band"));
    assert!(band.bottom() <= below(&mut ui), "{band:?} with the words typed");

    hold_option_space(&mut ui);
    // Words not yet final, so nothing goes in the field.
    hear(&mut ui, &engine.saying("fix the flaky test in hub"));
    hearing(&mut ui, "fix");

    let (grown, band, line) = (ui.bounds("comment-draft"), ui.bounds("comment-draft-band"), below(&mut ui));
    assert!(grown.size.height > field.size.height, "with the words being dictated: {field:?} to {grown:?}");
    assert!(band.bottom() <= line, "{band:?} over the line below it at {line:?}");
}

#[spec_link::spec(
    "diff/comments.md",
    "you-can-dictate-a-comment-as-you-dictate-a-prompt-by-holding-space-or-option-space-while-it-has-focus"
)]
#[gpui_kit::test]
fn hiding_the_diff_ends_its_recording_and_keeps_only_final_text(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    let workspace = ui.new_workspace();
    let engine = ready(&mut ui);
    std::fs::write(ui.worktree(&workspace).join("a.txt"), "one\ntwo\n").unwrap();
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    hold_option_space(&mut ui);
    let audio = engine.saying("fix the test. / in hub");
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");

    ui.press("secondary-w");
    let_go(&mut ui);

    assert!(!ui.cx.read_entity(&diff.file, |f, cx| f.draft.as_ref().unwrap().dictation.read(cx).is_dictating()));
    assert_eq!(ui.cx.read_entity(&diff.file, |f, cx| f.writing(cx).unwrap().text), "Fix the test.");
    ui.open_diff_of(&diff, "a.txt");
    assert!(live(&mut ui).is_none());
    assert!(ui.has("save-comment"));
}

#[spec_link::spec(
    "diff/comments.md",
    "you-can-dictate-a-comment-as-you-dictate-a-prompt-by-holding-space-or-option-space-while-it-has-focus"
)]
#[gpui_kit::test]
fn a_refresh_that_removes_the_diff_ends_dictation_in_its_retained_comment(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    let workspace = ui.new_workspace();
    let engine = ready(&mut ui);
    let path = ui.worktree(&workspace).join("a.txt");
    std::fs::write(&path, "one\ntwo\n").unwrap();
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    hold_option_space(&mut ui);
    let audio = engine.saying("fix the test. / in hub");
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");

    std::fs::write(&path, "one\n").unwrap();
    ui.cx.update_entity(&diff.review, desktop::review::Review::refresh);
    ui.wait("the comment to leave the refreshed diff", |ui| {
        ui.cx.read_entity(&diff.file, |f, cx| f.file(cx).is_none()) && !ui.has(dictation_ui::STOP)
    });

    assert!(!ui.cx.read_entity(&diff.file, |f, cx| f.draft.as_ref().unwrap().dictation.read(cx).is_dictating()));
    let_go(&mut ui);
    assert_eq!(ui.cx.read_entity(&diff.file, |f, cx| f.writing(cx).unwrap().text), "Fix the test.");
    std::fs::write(&path, "one\ntwo\n").unwrap();
    ui.cx.update_entity(&diff.review, desktop::review::Review::refresh);
    ui.wait("the retained comment to return", |ui| {
        ui.has("save-comment") && ui.cx.read_entity(&diff.file, |f, _| f.is_ready())
    });
    assert!(live(&mut ui).is_none());
    assert!(
        ui.cx.read_entity(&diff.file, |f, cx| f.draft.as_ref().unwrap().dictation.read(cx).can_dictate(cx)),
        "the returned comment is enabled"
    );
    let field = ui
        .cx
        .update_window(ui.handle, |_, window, _| window.within("comment-draft").find("input-state").bounds().center());
    ui.click_at(field.unwrap());
    assert!(
        ui.cx
            .update_window(ui.handle, |_, window, cx| {
                diff.file.read(cx).draft.as_ref().unwrap().input.focus_handle(cx).is_focused(window)
            })
            .unwrap()
    );
    hold_option_space(&mut ui);
    assert!(
        ui.cx.read_entity(&diff.file, |f, cx| f.draft.as_ref().unwrap().dictation.read(cx).is_dictating()),
        "the first press after the comment returns starts recording"
    );
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");
    ui.press("alt-escape");
}
