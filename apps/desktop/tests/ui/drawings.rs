//! An SVG shows as its picture in the file tab and the diff, as an image does, with a switch to its source. The worker
//! sends one as text, as a fake hub holding made-up drawings does.

#![cfg(test)]

use gpui_kit::{AppContext as _, TestAppContext};
use protocol::attachment::describe_size;
use protocol::model::{CommitId, FileContents, GitDiff, WorktreeFiles};

use crate::images::in_a_workspace;
use crate::support::Ui;
use desktop::file_diff::DiffView;
use desktop::file_view::FileView;
use desktop::image_diff::Shown;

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
    "a-changed-svg-drawing-is-compared-as-a-changed-image-is-and-source-at-the-end-of-its-bar-shows-its-lines"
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
    "a-changed-svg-drawing-is-compared-as-a-changed-image-is-and-source-at-the-end-of-its-bar-shows-its-lines"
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
