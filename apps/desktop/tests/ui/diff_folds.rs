//! The lines git leaves out of a diff, folded around each change, and what's opened of them. These open on a fake hub
//! holding a made-up diff and base.

#![cfg(test)]

use gpui_kit::{AppContext as _, TestAppContext};

use crate::diff_lines::{a_long_file_on_a_fake_hub, changed_on_a_fake_hub, down_at_the_end, up_at_the_top};

#[spec_link::spec(
    "diff/file-tab.md",
    "a-file-s-changes-show-with-three-lines-either-side-and-the-lines-between-fold-into-a-row-that-says-how-many-there-are"
)]
#[gpui_kit::test]
fn the_lines_git_left_out_open_from_the_change_a_step_at_a_time(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = a_long_file_on_a_fake_hub(cx);
    assert!(ui.cx.read_entity(&diff.file, |f, _| f.has_read_the_base()), "the file as it was fills in the folds");
    assert!(ui.has(up_at_the_top()) && ui.has(down_at_the_end()));

    ui.click(up_at_the_top());

    assert!(ui.has(up_at_the_top()), "twenty of the 26 lines above the change show, and the rest stay folded");
    ui.click(up_at_the_top());
    assert!(!ui.has(up_at_the_top()), "and the rest show the next time");
    ui.click(down_at_the_end());
    assert!(!ui.has(down_at_the_end()), "the seven below show at once, as there are fewer than twenty");
}

#[spec_link::spec(
    "diff/file-tab.md",
    "what-you-ve-opened-of-a-file-stays-open-when-its-diff-updates-such-as-at-the-end-of-a-turn-and-while-another-file-shows"
)]
#[gpui_kit::test]
fn what_was_opened_stays_open_while_another_file_shows_and_folds_once_the_tab_closes(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = a_long_file_on_a_fake_hub(cx);
    ui.click(down_at_the_end());

    ui.open_diff_of(&diff, "other.txt");
    ui.open_diff_of(&diff, "long.txt");
    assert!(!ui.has(down_at_the_end()), "the lines opened below the change are still open");
    ui.press("secondary-w");
    ui.open_diff_of(&diff, "long.txt");

    assert!(ui.has(down_at_the_end()), "and fold again once the tab has closed");
}

/// Changes to lines 10 and 30 of `long.txt`, with the 13 lines between them folded.
const TWO_CHANGES: &str = "diff --git a/long.txt b/long.txt
index 1f2e3d4..5c6b7a8 100644
--- a/long.txt
+++ b/long.txt
@@ -7,7 +7,7 @@
 line 7
 line 8
 line 9
-line 10
+line ten
 line 11
 line 12
 line 13
@@ -27,7 +27,7 @@
 line 27
 line 28
 line 29
-line 30
+line thirty
 line 31
 line 32
 line 33
";

#[spec_link::spec(
    "diff/file-tab.md",
    "a-file-s-changes-show-with-three-lines-either-side-and-the-lines-between-fold-into-a-row-that-says-how-many-there-are"
)]
#[gpui_kit::test]
fn the_lines_between_two_changes_no_more_than_twenty_apart_open_at_once(cx: &mut TestAppContext) {
    let long = Vec::from_fn(40, |n| format!("line {}\n", n + 1)).concat();
    let (_hub, mut ui, diff, _) = changed_on_a_fake_hub(cx, TWO_CHANGES, &[("long.txt", long)]);
    ui.open_diff_of(&diff, "long.txt");
    let between = ("fold-all", 14_usize);
    assert!(ui.has(between), "one fold between them, with an arrow that opens all of it");

    ui.click(between);

    assert!(!ui.has(between), "every line between them shows");
    assert_eq!(ui.cx.read_entity(&diff.file, |f, _| f.shows_line(20)).as_deref(), Some("line 20"));
}
