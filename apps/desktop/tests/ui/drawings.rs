//! An SVG shows as its picture in the file tab and the diff, as an image does, with a switch to its source. The worker
//! sends one as text, as a fake hub holding made-up drawings does.

#![cfg(test)]

use gpui_kit::{AppContext as _, Focusable as _, TestAppContext};
use protocol::attachment::describe_size;
use protocol::model::{CommitId, FileContents, GitDiff, WorktreeFiles};

use crate::images::in_a_workspace;
use crate::support::Ui;
use desktop::file_diff::DiffView;
use desktop::file_view::FileView;
use desktop::image_diff::Shown;
use desktop::workspace_pane::Showing;

/// 40 by 30, with a square 4 wide whose left is at `x`, on one line, so moving it changes one line.
fn drawing(x: u32) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect x="{x}" y="10" width="4" height="4"/></svg>
"#
    )
}

fn described(svg: &str) -> String {
    format!("SVG · 40 × 30 · {}", describe_size(svg.len() as u64))
}

fn as_text(svg: &str) -> FileContents {
    FileContents::Text { text: svg.to_string() }
}

#[gpui_kit::test]
fn an_svg_opened_from_all_files_shows_as_its_picture_and_source_shows_its_lines(cx: &mut TestAppContext) {
    let svg = drawing(10);
    let (_hub, mut ui) = in_a_workspace(cx, |world, _| {
        world.worktree = WorktreeFiles { paths: vec!["logo.svg".to_string()], folders: Vec::new(), truncated: false };
        world.worktree_files.insert("logo.svg".to_string(), as_text(&svg));
    });
    ui.click("sidebar-tab-all-files");
    ui.wait("All files to list it", |ui| ui.has("all-file-logo.svg"));
    let viewer = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().map(|d| d.viewer.clone())).unwrap();
    let picture = |ui: &mut Ui<'_>| ui.cx.update(|cx| viewer.read(cx).shown_image(cx));

    ui.click("all-file-logo.svg");

    ui.wait("its picture", |ui| picture(ui).is_some());
    assert_eq!(picture(&mut ui), Some(described(&svg)));
    ui.click("file-source");
    assert_eq!(picture(&mut ui), None);
    assert_eq!(ui.cx.read_entity(&viewer, FileView::shown_text), Some(svg.clone()));
    ui.click("file-preview");
    assert_eq!(picture(&mut ui), Some(described(&svg)));
}

/// Its source has the diff's own views, and the file tab's Preview, which shows it as pictures again without changing
/// how a Markdown file's diff shows. Both go by the file tab's choice. A comment begun on its lines lets go of the keys
/// as they go.
#[spec_link::spec(
    "diff/images.md",
    "before-and-after-show-one-side-at-a-time-so-flipping-between-them-makes-what-changed-jump-out"
)]
#[spec_link::spec(
    "diff/images.md",
    "a-changed-svg-drawing-is-compared-as-a-changed-image-is-and-source-at-the-end-of-its-file-bar-shows-its-lines"
)]
#[spec_link::spec(
    "diff/images.md",
    "choosing-source-or-preview-for-a-drawing-here-also-chooses-it-for-a-file-opened-from-all-files-and-the-other-way-round"
)]
#[gpui_kit::test]
fn a_changed_svg_compares_as_pictures_and_source_shows_its_lines(cx: &mut TestAppContext) {
    let (before, after) = (drawing(10), drawing(20));
    let patch = format!(
        "diff --git a/logo.svg b/logo.svg\nindex 1a2b3c4..5d6e7f8 100644\n--- a/logo.svg\n+++ b/logo.svg\n@@ -1 +1 @@\n-{before}+{after}"
    );
    let (_hub, mut ui) = in_a_workspace(cx, |world, workspace| {
        let base_commit = CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5");
        world.diffs.insert(workspace.clone(), GitDiff { base_commit, patch, truncated: false });
        world.base_files.insert("logo.svg".to_string(), as_text(&before));
        world.worktree_files.insert("logo.svg".to_string(), as_text(&after));
    });
    let diff = ui.open_changes();
    let image = ui.cx.read_entity(&diff.file, |f, _| f.image.clone());
    let changed = |ui: &Ui<'_>| ui.cx.read_entity(&image, |image, _| image.difference());

    ui.open_diff_of(&diff, "logo.svg");
    ui.wait("both pictures", |ui| ui.cx.read_entity(&image, |image, _| image.described().1 != "loading"));

    assert_eq!(ui.cx.read_entity(&image, |image, _| image.described()), (described(&before), described(&after)));
    ui.click("image-difference");
    ui.wait("them to be compared", |ui| changed(ui).is_some());
    assert_eq!(changed(&ui).as_deref(), Some("32 pixels in 1 place"));
    ui.click("file-source");
    let line = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, |f, _| f.shows_line(1));
    ui.wait("its lines", |ui| line(ui).is_some());
    assert_eq!(line(&ui).as_deref(), Some(after.trim_end()));
    ui.start_comment(&diff, "logo.svg", 1);
    ui.click("file-preview");
    assert!(ui.has("images-difference"), "its pictures, compared as they were");
    assert_eq!(ui.cx.read_entity(&diff.file, desktop::file_diff::FileDiff::shown_as), DiffView::Unified);
    ui.click("image-before");
    ui.press("space");
    assert_eq!(ui.cx.read_entity(&image, |image, _| image.shown()), Shown::After, "Space reaches the pictures");
}

/// Source chosen for a file opened from All files shows a changed drawing's lines in its diff too.
#[spec_link::spec(
    "diff/images.md",
    "choosing-source-or-preview-for-a-drawing-here-also-chooses-it-for-a-file-opened-from-all-files-and-the-other-way-round"
)]
#[gpui_kit::test]
fn source_chosen_in_all_files_shows_a_changed_drawing_s_lines(cx: &mut TestAppContext) {
    let (before, after) = (drawing(10), drawing(20));
    let patch = format!(
        "diff --git a/logo.svg b/logo.svg\nindex 1a2b3c4..5d6e7f8 100644\n--- a/logo.svg\n+++ b/logo.svg\n@@ -1 +1 @@\n-{before}+{after}"
    );
    let (_hub, mut ui) = in_a_workspace(cx, |world, workspace| {
        let base_commit = CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5");
        world.diffs.insert(workspace.clone(), GitDiff { base_commit, patch, truncated: false });
        world.worktree = WorktreeFiles { paths: vec!["logo.svg".to_string()], folders: Vec::new(), truncated: false };
        world.base_files.insert("logo.svg".to_string(), as_text(&before));
        world.worktree_files.insert("logo.svg".to_string(), as_text(&after));
    });
    let diff = ui.open_changes();
    ui.click("sidebar-tab-all-files");
    ui.wait("All files to list it", |ui| ui.has("all-file-logo.svg"));
    let viewer = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().map(|d| d.viewer.clone())).unwrap();
    ui.click("all-file-logo.svg");
    ui.wait("its picture", |ui| ui.cx.update(|cx| viewer.read(cx).shown_image(cx)).is_some());

    ui.click("file-source");
    ui.click("sidebar-tab-changes");
    ui.open_diff_of(&diff, "logo.svg");

    let line = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, |f, _| f.shows_line(1));
    ui.wait("its lines", |ui| line(ui).is_some());
    assert_eq!(line(&ui).as_deref(), Some(after.trim_end()));
    assert!(!ui.has("images-side-by-side"), "rather than its pictures");
}

/// A diff of `logo.svg` from `before` to `after`, which git says of as `patch` does.
fn drawing_changed<'a>(
    cx: &'a mut TestAppContext,
    patch: String,
    before: Option<&str>,
    after: Option<&str>,
) -> (crate::support::FakeHub, Ui<'a>, crate::support::Diff) {
    let (hub, mut ui) = in_a_workspace(cx, |world, workspace| {
        let base_commit = CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5");
        world.diffs.insert(workspace.clone(), GitDiff { base_commit, patch, truncated: false });
        if let Some(before) = before {
            world.base_files.insert("logo.svg".to_string(), as_text(before));
        }
        if let Some(after) = after {
            world.worktree_files.insert("logo.svg".to_string(), as_text(after));
        }
    });
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "logo.svg");
    (hub, ui, diff)
}

fn sides(ui: &Ui<'_>, diff: &crate::support::Diff) -> (String, String) {
    let image = ui.cx.read_entity(&diff.file, |f, _| f.image.clone());
    ui.cx.read_entity(&image, |image, _| image.described())
}

fn drawn(ui: &mut Ui<'_>, diff: &crate::support::Diff) {
    ui.wait("both sides", |ui| {
        let (before, after) = sides(ui, diff);
        before != "loading" && after != "loading"
    });
}

#[spec_link::spec(
    "diff/images.md",
    "a-changed-svg-drawing-is-compared-as-a-changed-image-is-and-source-at-the-end-of-its-file-bar-shows-its-lines"
)]
#[gpui_kit::test]
fn a_drawing_the_branch_adds_has_only_source_on_its_file_bar(cx: &mut TestAppContext) {
    let after = drawing(20);
    let patch = format!(
        "diff --git a/logo.svg b/logo.svg\nnew file mode 100644\nindex 0000000..5d6e7f8\n--- /dev/null\n+++ b/logo.svg\n@@ -0,0 +1 @@\n+{after}"
    );
    let (_hub, mut ui, diff) = drawing_changed(cx, patch, None, Some(&after));

    drawn(&mut ui, &diff);

    assert_eq!(sides(&ui, &diff), ("none".to_string(), described(&after)));
    assert!(ui.has("file-source"), "Source, to show its lines");
    assert!(!ui.has("images-side-by-side") && !ui.has("image-before"), "and nothing to compare it with");
}

#[spec_link::spec(
    "diff/images.md",
    "a-changed-svg-drawing-is-compared-as-a-changed-image-is-and-source-at-the-end-of-its-file-bar-shows-its-lines"
)]
#[gpui_kit::test]
fn a_side_of_a_drawing_that_can_t_be_drawn_says_so(cx: &mut TestAppContext) {
    let (before, after) = ("<svg\n", drawing(20));
    let patch = format!(
        "diff --git a/logo.svg b/logo.svg\nindex 1a2b3c4..5d6e7f8 100644\n--- a/logo.svg\n+++ b/logo.svg\n@@ -1 +1 @@\n-{before}+{after}"
    );
    let (_hub, mut ui, diff) = drawing_changed(cx, patch, Some(before), Some(&after));

    drawn(&mut ui, &diff);

    assert_eq!(sides(&ui, &diff), ("This image couldn't be read".to_string(), described(&after)));
}

#[spec_link::spec(
    "diff/images.md",
    "a-changed-svg-drawing-is-compared-as-a-changed-image-is-and-source-at-the-end-of-its-file-bar-shows-its-lines"
)]
#[gpui_kit::test]
fn a_drawing_git_holds_as_binary_has_no_source(cx: &mut TestAppContext) {
    let patch = "diff --git a/logo.svg b/logo.svg\nindex 1a2b3c4..5d6e7f8 100644\nBinary files a/logo.svg and b/logo.svg differ\n";
    let (before, after) = (drawing(10), drawing(20));
    let (_hub, mut ui, diff) = drawing_changed(cx, patch.to_string(), Some(&before), Some(&after));

    drawn(&mut ui, &diff);

    assert!(!ui.has("file-source"));
    assert!(ui.has("images-side-by-side"), "its pictures, compared");
}

/// Its lines had the keyboard, and the window's keys still work once its pictures show in their place.
#[gpui_kit::test]
fn a_changed_svg_s_lines_let_go_of_the_keyboard_as_its_pictures_show(cx: &mut TestAppContext) {
    let (before, after) = (drawing(10), drawing(20));
    let patch = format!(
        "diff --git a/logo.svg b/logo.svg\nindex 1a2b3c4..5d6e7f8 100644\n--- a/logo.svg\n+++ b/logo.svg\n@@ -1 +1 @@\n-{before}+{after}"
    );
    let (_hub, mut ui) = in_a_workspace(cx, |world, workspace| {
        let base_commit = CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5");
        world.diffs.insert(workspace.clone(), GitDiff { base_commit, patch, truncated: false });
        world.base_files.insert("logo.svg".to_string(), as_text(&before));
        world.worktree_files.insert("logo.svg".to_string(), as_text(&after));
    });
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "logo.svg");
    ui.click("file-source");
    ui.wait("its lines", |ui| ui.cx.read_entity(&diff.file, |f, _| f.shows_line(1)).is_some());
    let file = diff.file.clone();
    ui.cx.update_window(ui.handle, |_, window, cx| window.focus(&file.focus_handle(cx), cx)).unwrap();
    ui.frame();

    ui.click("file-preview");
    ui.press("ctrl-tab");

    let showing = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.showing());
    assert_eq!(showing, Showing::Chat, "Ctrl-Tab moved on from the file tab");
}
