//! The lines git leaves out of a diff, folded around each change, and what's opened of them. These open on a fake hub
//! holding a made-up diff and base.

#![cfg(test)]

use std::fmt::Write as _;

use gpui_kit::{AppContext as _, TestAppContext};

use crate::diff_lines::{
    a_long_file_on_a_fake_hub, changed_on_a_fake_hub, down_at_the_end, reloading_file_on_a_fake_hub, summary_of,
    up_at_the_top,
};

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

/// A file over the 4 MB of text the hub sends at once is too big to read whole, so its lines are read as they open.
#[spec_link::spec(
    "diff/file-tab.md",
    "what-you-ve-opened-of-a-file-stays-open-when-its-diff-updates-such-as-at-the-end-of-a-turn-and-while-another-file-shows"
)]
#[spec_link::spec(
    "diff/file-tab.md",
    "a-file-s-folds-open-however-big-the-file-is-unless-the-file-as-it-was-at-the-base-can-t-be-read"
)]
#[gpui_kit::test]
fn the_lines_of_a_file_too_big_to_read_whole_are_read_as_they_open(cx: &mut TestAppContext) {
    let lines = (1..=200_000).fold(String::new(), |mut text, n| {
        let _ = writeln!(text, "line {n:>20}");
        text
    });
    let line = |n: u32| format!("line {n:>20}");
    let head = "diff --git a/big.txt b/big.txt\nindex 1111111..2222222 100644\n--- a/big.txt\n+++ b/big.txt\n";
    let hunk_mid = format!(
        "@@ -99997,7 +99997,8 @@\n {}\n {}\n {}\n-{}\n+line one hundred thousand\n+and one\n {}\n {}\n {}\n",
        line(99_997),
        line(99_998),
        line(99_999),
        line(100_000),
        line(100_001),
        line(100_002),
        line(100_003),
    );
    let hunk_top =
        format!("@@ -1,5 +1,5 @@\n {}\n-{}\n+line two\n {}\n {}\n {}\n", line(1), line(2), line(3), line(4), line(5));
    let first_hunk = format!("{head}{hunk_mid}");
    let two_hunks = format!("{head}{hunk_top}{hunk_mid}");
    let (_fake, mut ui, diff, workspace) =
        reloading_file_on_a_fake_hub(cx, "big.txt", lines, vec![("v1", first_hunk), ("v2", two_hunks)]);
    let (below, further) = (("fold-down", 100_004_usize), ("fold-down", 100_024_usize));
    ui.wait("how many lines it has", |ui| ui.cx.read_entity(&diff.file, |f, _| f.has_read_the_base()));
    assert!(ui.has(below) && ui.has(("fold-up", 1_usize)), "folds that open, above the change and to the end");

    ui.click(below);

    let last = format!("line {:>20}", 100_023);
    ui.wait("the twenty lines below the change", |ui| {
        ui.cx.read_entity(&diff.file, |f, _| f.shows_line(100_024)).is_some_and(|line| line == last)
    });
    assert!(ui.has(further) && !ui.has(below), "the fold starts after them");

    // A change near the top makes the sides again, which keep what was read.
    ui.view().feed().unwrap().take_observation(summary_of(&workspace, "big.txt", "v2", 2));
    ui.wait("the sides made again with the change near the top", |ui| {
        ui.cx.read_entity(&diff.file, |f, cx| f.is_ready() && f.file(cx).is_some_and(|f| f.hunks().len() == 2))
    });
    let shown = ui.cx.read_entity(&diff.file, |f, _| f.shows_line(100_024));
    assert_eq!(shown.as_deref(), Some(&*last), "the lines read still show, without being read again");
}

#[spec_link::spec(
    "diff/file-tab.md",
    "what-you-ve-opened-of-a-file-stays-open-when-its-diff-updates-such-as-at-the-end-of-a-turn-and-while-another-file-shows"
)]
#[gpui_kit::test]
fn what_was_opened_stays_open_when_the_diff_loads_again(cx: &mut TestAppContext) {
    let lines = (1..=40).map(|n| format!("line {n}\n")).collect::<Vec<_>>().concat();
    let one_hunk = "diff --git a/long.txt b/long.txt\nindex 1f2e3d4..5c6b7a8 100644\n--- a/long.txt\n+++ b/long.txt\n\
         @@ -27,7 +27,7 @@\n line 27\n line 28\n line 29\n-line 30\n+line thirty\n line 31\n line 32\n line 33\n";
    let two_hunks = "diff --git a/long.txt b/long.txt\nindex 1f2e3d4..9999999 100644\n--- a/long.txt\n+++ b/long.txt\n\
         @@ -1,5 +1,5 @@\n line 1\n-line 2\n+line two\n line 3\n line 4\n line 5\n\
         @@ -27,7 +27,7 @@\n line 27\n line 28\n line 29\n-line 30\n+line thirty\n line 31\n line 32\n line 33\n";
    let (_fake, mut ui, diff, workspace) = reloading_file_on_a_fake_hub(
        cx,
        "long.txt",
        lines,
        vec![("v1", one_hunk.to_string()), ("v2", two_hunks.to_string())],
    );
    ui.click(down_at_the_end());

    ui.view().feed().unwrap().take_observation(summary_of(&workspace, "long.txt", "v2", 2));

    ui.wait("the change near the top", |ui| {
        ui.cx.read_entity(&diff.file, |f, cx| f.file(cx).is_some_and(|f| f.hunks().len() == 2))
    });
    assert!(!ui.has(down_at_the_end()), "the lines opened below the change are still open");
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
