//! The app decides how the window shows images, so tests open on an in-memory hub holding made-up images. A Markdown
//! file in the file tab draws the images it points to in its worktree, as a reply draws the copies the hub kept.

#![cfg(test)]

use std::io::Cursor;

use desktop::image_diff::{Comparison, Shown, comparison};
use gpui_kit::{AppContext as _, Pixels, TestAppContext, px};
use protocol::attachment::{AttachmentBytes, MediaType, describe_size};
use protocol::client::chat_controls::ChatStatus;
use protocol::comparison::DiffRange;
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, CommitId, FileContents, FileVersion, GitDiff, WorktreeFiles,
};
use protocol::worker::{CompareFile, FileReadAt};
use test_hub::{TestHub, Turn};

use crate::all_files::{browsing_on_a_hub_with, rendered};
use crate::support::{Diff, Ui, open_on_the_chat};

pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
    marked_png(width, height, &[])
}

/// All one colour but for each of `marks`, which is another.
fn marked_png(width: u32, height: u32, marks: &[(u32, u32)]) -> Vec<u8> {
    let mut image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]));
    for (x, y) in marks {
        image.put_pixel(*x, *y, image::Rgba([30, 30, 200, 255]));
    }
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// Inside what both cover: six pixels, close together.
const MARKS: [(u32, u32); 6] = [(5, 5), (6, 5), (7, 5), (5, 6), (6, 6), (7, 6)];

fn described(png: &[u8], width: u32, height: u32) -> String {
    format!("PNG · {width} × {height} · {}", describe_size(png.len() as u64))
}

fn sides(ui: &Ui<'_>, diff: &Diff) -> (String, String) {
    let image = ui.cx.read_entity(&diff.file, |f, _| f.image.clone());
    ui.cx.read_entity(&image, |image, _| image.described())
}

fn said(ui: &mut Ui<'_>, diff: &Diff) -> Vec<String> {
    let image = ui.cx.read_entity(&diff.file, |f, _| f.image.clone());
    ui.cx.update(|cx| image.read(cx).said_in_strip(cx))
}

/// An image's size, as the strip says it when there's no need to say what kind it is.
fn sized(png: &[u8], width: u32, height: u32) -> String {
    format!("{width} × {height} · {}", describe_size(png.len() as u64))
}

fn compare(ui: &mut Ui<'_>, diff: &Diff, path: &str) -> (String, String) {
    ui.open_diff_of(diff, path);
    ui.wait("both sides", |ui| {
        let (before, after) = sides(ui, diff);
        before != "loading" && after != "loading"
    });
    sides(ui, diff)
}

/// It only says each image differs.
const PATCH: &str = "diff --git a/gone.png b/gone.png
deleted file mode 100644
index 1a2b3c4..0000000
Binary files a/gone.png and /dev/null differ
diff --git a/new.png b/new.png
new file mode 100644
index 0000000..5d6e7f8
Binary files /dev/null and b/new.png differ
diff --git a/shot.png b/shot.png
index 9a8b7c6..5e4d3c2 100644
Binary files a/shot.png and b/shot.png differ
";

pub(crate) fn read_as_image(data: &[u8]) -> FileContents {
    FileContents::Image { media_type: MediaType::Png, data: AttachmentBytes::new(data.to_vec()), version: None }
}

pub(crate) fn in_a_workspace(
    cx: &mut TestAppContext,
    setup: impl FnOnce(&TestHub, &protocol::model::WorkspaceId),
) -> (TestHub, Ui<'_>) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, Turn::Idle, Vec::new());
    setup(&hub, &workspace);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace files", |ui| ui.view().selected() == Some(&workspace) && ui.has("sidebar-tab-all-files"));
    (hub, ui)
}

/// `shot.png`, 30 by 20, which the workspace makes 40 by 20 with [`MARKS`] in it, `gone.png`, which it removes, and
/// `new.png`, which it adds.
fn changing_an_image(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, Diff, [Vec<u8>; 3]) {
    let (before, after, added) = (png(30, 20), marked_png(40, 20, &MARKS), png(10, 10));
    let (hub, mut ui) = in_a_workspace(cx, |hub, workspace| {
        let base_commit = CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5");
        hub.set_diff(workspace, GitDiff { base_commit, patch: PATCH.to_string(), truncated: false });
        hub.set_base_file("shot.png", read_as_image(&before));
        hub.set_base_file("gone.png", read_as_image(&png(20, 10)));
        hub.set_worktree_file("shot.png", read_as_image(&after));
        hub.set_worktree_file("new.png", read_as_image(&added));
    });
    let diff = ui.open_changes();
    (hub, ui, diff, [before, after, added])
}

/// What it is goes by its bytes, so a screenshot saved without `.png` is still drawn.
#[gpui_kit::test]
fn an_image_opened_from_all_files_says_what_kind_it_is_and_how_big(cx: &mut TestAppContext) {
    let shot = png(30, 20);
    let (_hub, mut ui) = in_a_workspace(cx, |hub, _| {
        hub.set_worktree(WorktreeFiles { paths: vec!["shot".to_string()], folders: Vec::new(), truncated: false });
        hub.set_worktree_file("shot", read_as_image(&shot));
    });
    ui.click("sidebar-tab-all-files");
    ui.wait("All files to list it", |ui| ui.has("all-file-shot"));
    let viewer = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().map(|d| d.viewer.clone())).unwrap();

    ui.click("all-file-shot");

    ui.wait("the image", |ui| ui.cx.read_entity(&viewer, |v, cx| v.shown_image(cx).is_some()));
    assert_eq!(ui.cx.read_entity(&viewer, desktop::file_view::FileView::shown_image), Some(described(&shot, 30, 20)));
}

#[gpui_kit::test]
fn a_changed_image_shows_as_it_was_and_as_it_is_side_by_side_to_start_with(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, [before, after, _]) = changing_an_image(cx);

    let shown = compare(&mut ui, &diff, "shot.png");

    assert_eq!(shown, (described(&before, 30, 20), described(&after, 40, 20)));
    assert!(ui.has("images-side-by-side"));
    assert_eq!(ui.cx.update(|cx| comparison(cx)), Comparison::SideBySide);
    let each = [format!("Before {}", described(&before, 30, 20)), format!("After {}", described(&after, 40, 20))];
    assert_eq!(said(&mut ui, &diff), each, "each over its column");
}

#[gpui_kit::test]
fn a_changed_image_flips_between_its_sides_in_one_place(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, [before, after, _]) = changing_an_image(cx);
    compare(&mut ui, &diff, "shot.png");
    let image = ui.cx.read_entity(&diff.file, |f, _| f.image.clone());
    let shown = |ui: &Ui<'_>| ui.cx.read_entity(&image, |image, _| image.shown());

    ui.click("image-before");

    assert!(ui.has("images-flip") && !ui.has("images-side-by-side"));
    assert_eq!(shown(&ui), Shown::Before);
    assert_eq!(said(&mut ui, &diff), [format!("Before {}", described(&before, 30, 20))]);
    ui.press("space");
    assert_eq!(shown(&ui), Shown::After, "Space flips it");
    assert_eq!(said(&mut ui, &diff), [format!("After {}", described(&after, 40, 20))]);
    ui.click("images-flip");
    assert_eq!(shown(&ui), Shown::Before, "and so does a click on it");
    ui.click("image-after");
    assert_eq!(shown(&ui), Shown::After);
    assert_eq!(ui.cx.update(|cx| comparison(cx)), Comparison::Flip, "kept for every workspace");
}

/// The images are compared from their top left, so the ten columns only the image after has aren't counted.
#[gpui_kit::test]
fn a_changed_image_shows_what_changed_pixel_for_pixel(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, [before, after, _]) = changing_an_image(cx);
    compare(&mut ui, &diff, "shot.png");
    let image = ui.cx.read_entity(&diff.file, |f, _| f.image.clone());
    assert_eq!(ui.cx.read_entity(&image, |image, _| image.difference()), None, "not compared until it's chosen");

    ui.click("image-difference");

    ui.wait("them to be compared", |ui| ui.cx.read_entity(&image, |image, _| image.difference()).is_some());
    let difference = ui.cx.read_entity(&image, |image, _| image.difference());
    assert_eq!(difference.as_deref(), Some("6 pixels in 1 place"));
    assert!(ui.has("images-difference"));
    let both = [format!("Before {}", sized(&before, 30, 20)), format!("After {}", sized(&after, 40, 20))];
    let told = [both[0].clone(), both[1].clone(), "6 pixels in 1 place".to_string()];
    assert_eq!(said(&mut ui, &diff), told, "both, without what kind, since they're the same");
}

#[gpui_kit::test]
fn an_added_image_has_only_the_side_after(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, [_, _, added]) = changing_an_image(cx);

    let shown = compare(&mut ui, &diff, "new.png");

    assert_eq!(shown, ("none".to_string(), described(&added, 10, 10)));
    assert!(!ui.has("image-after") && !ui.has("image-difference"), "nothing to compare it with");
    assert_eq!(said(&mut ui, &diff), [format!("Added {}", described(&added, 10, 10))]);
}

#[gpui_kit::test]
fn a_removed_image_has_only_the_side_before(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = changing_an_image(cx);

    let shown = compare(&mut ui, &diff, "gone.png");

    let gone = png(20, 10);
    assert_eq!(shown, (described(&gone, 20, 10), "none".to_string()));
    assert_eq!(said(&mut ui, &diff), [format!("Removed {}", described(&gone, 20, 10))]);
}

#[gpui_kit::test]
fn a_file_opened_while_before_is_chosen_starts_at_after(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = changing_an_image(cx);
    compare(&mut ui, &diff, "shot.png");
    ui.click("image-before");
    let image = ui.cx.read_entity(&diff.file, |f, _| f.image.clone());
    assert_eq!(ui.cx.read_entity(&image, |image, _| image.shown()), Shown::Before);

    compare(&mut ui, &diff, "new.png");
    compare(&mut ui, &diff, "shot.png");

    assert_eq!(ui.cx.read_entity(&image, |image, _| image.shown()), Shown::After);
    assert_eq!(ui.cx.update(|cx| comparison(cx)), Comparison::Flip, "still flipped between them");
}

/// Cmd-W closes the tab while the window is being updated, which GPUI leaves out of letting go of an image then.
#[gpui_kit::test]
fn a_changed_image_lets_go_of_its_pictures_once_its_tab_closes(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = changing_an_image(cx);
    compare(&mut ui, &diff, "shot.png");
    ui.click("image-difference");
    let image = ui.cx.read_entity(&diff.file, |f, _| f.image.clone());
    ui.wait("them to be compared", |ui| ui.cx.read_entity(&image, |image, _| image.difference()).is_some());
    ui.frame();
    let pictures = ui.cx.read_entity(&image, |image, _| image.pictures());
    let on_gpu = |ui: &mut Ui<'_>| {
        let handle = ui.handle;
        let pictures = pictures.clone();
        ui.cx
            .update_window(handle, move |_, window, _| {
                pictures.iter().filter(|p| window.has_image_atlas_entry(p)).count()
            })
            .unwrap()
    };
    assert_eq!(on_gpu(&mut ui), 3, "before, after and what changed, as they've been drawn");

    ui.press("secondary-w");

    ui.wait("them to be let go of", |ui| on_gpu(ui) == 0);
}

#[gpui_kit::test]
fn the_image_after_is_read_again_with_the_diff(cx: &mut TestAppContext) {
    let (hub, mut ui, diff, [before, _, _]) = changing_an_image(cx);
    let workspace = hub.workspaces()[0].id.clone();
    compare(&mut ui, &diff, "shot.png");
    let again = png(50, 20);
    hub.set_worktree_file("shot.png", read_as_image(&again));
    let base_commit = CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5");
    let changed = ChangedFile {
        path: "shot.png".to_string(),
        from: None,
        status: ChangeStatus::Modified,
        lines: None,
        version: Some(FileVersion::of(&again)),
        name_not_utf8: false,
    };
    hub.connected_worker(&workspace).set_changes(ChangeSummary::new(base_commit, vec![changed]));

    ui.open_changes();

    ui.wait("the new image", |ui| sides(ui, &diff).1 == described(&again, 50, 20));
    assert_eq!(sides(&ui, &diff).0, described(&before, 30, 20), "the base hasn't changed");
}

#[gpui_kit::test]
fn a_committed_image_replaces_the_worktree_image_at_the_same_path(cx: &mut TestAppContext) {
    let (hub, mut ui, diff, [_, _, added]) = changing_an_image(cx);
    let worker = hub.worker(&hub.workspaces()[0].id);
    let committed = png(20, 15);
    hub.set_base_file("new.png", read_as_image(&committed));
    compare(&mut ui, &diff, "new.png");
    let held = hub.hold_worker().of::<CompareFile>();
    let tip = CommitId::from("a".repeat(40));
    let range = DiffRange { base: "main".into(), tip: Some(tip.clone()) };

    ui.cx.update_entity(&diff.review, |review, cx| review.compare(Some(range), cx));
    ui.wait("the committed patch", |_| held.runs() > 0);
    assert_eq!(sides(&ui, &diff).1, "loading");
    assert!(!ui.has("show-current-file"));
    held.release();

    ui.wait("the committed image", |ui| sides(ui, &diff).1 == described(&committed, 20, 15));
    assert!(!ui.has("show-current-file"));
    assert_eq!(worker.asked::<FileReadAt>()[0].commit, tip);
    let worktree = DiffRange { base: "main".into(), tip: None };
    ui.cx.update_entity(&diff.review, |review, cx| review.compare(Some(worktree), cx));
    ui.wait("the worktree image again", |ui| sides(ui, &diff).1 == described(&added, 10, 10));
    assert!(ui.has("show-current-file"));
}

/// One beside it is drawn, and a click opens it over the window. One above the worktree, or on the web, isn't read. A
/// diagram is drawn as a reply's is.
#[gpui_kit::test]
fn a_markdown_file_draws_the_images_it_points_to_in_the_worktree(cx: &mut TestAppContext) {
    let images =
        "![The board](screens/board.png)\n\n![Above it](../secret.png)\n\n![On the web](https://example.com/a.png)";
    let diagram = "```mermaid\nflowchart TD\n  A[Ask] --> B[Decide]\n  B --> C[Build]\n```";
    let plan = format!("# Plan\n\n{images}\n\n{diagram}\n");
    let (_hub, mut ui, _) = browsing_on_a_hub_with(cx, |hub| {
        hub.update_all_files(|files| files.worktree.paths.push("plan.md".to_string()));
        hub.set_worktree_file("plan.md", FileContents::Text { text: plan, version: None });
        let board =
            FileContents::Image { media_type: MediaType::Png, data: AttachmentBytes::new(png(4, 40)), version: None };
        hub.set_worktree_file("screens/board.png", board);
    });

    ui.click("all-file-plan.md");
    ui.wait("the file, rendered", |ui| rendered(ui).is_some());
    ui.wait("its picture, from the worktree", |ui| ui.shown("linked-image/").len() == 1);

    let image = ui.shown("linked-image/").remove(0);
    assert!(ui.bounds(image.clone()).size.height >= px(40.0), "as tall as it is");
    ui.click(image);
    assert!(ui.has_dialog() && ui.shown("opened-picture").len() == 1, "a click opens it");
    ui.press("escape");

    ui.wait("the diagram", |ui| {
        ui.shown("diagram/").first().is_some_and(|diagram| ui.bounds(diagram.clone()).size.height > px(150.0))
    });
}

/// The summary of the changes says nothing of a picture, so it's read again as each turn ends with the file in front,
/// or as the tab comes in front after one ended behind it.
#[gpui_kit::test]
fn a_picture_that_changed_shows_as_it_is_after_a_turn(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    hub.set_worktree(WorktreeFiles { paths: Vec::new(), folders: vec!["docs".to_string()], truncated: false });
    hub.set_worktree_folder(
        "docs",
        WorktreeFiles {
            paths: vec!["docs/plan.md".to_string(), "docs/shot.png".to_string()],
            folders: Vec::new(),
            truncated: false,
        },
    );
    let plan = FileContents::Text { text: "# Plan\n\n![The shot](shot.png)\n".into(), version: None };
    hub.set_worktree_file("docs/plan.md", plan);
    hub.set_worktree_file("docs/shot.png", read_as_image(&png(4, 100)));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.click("sidebar-tab-all-files");
    ui.wait("All files to list docs", |ui| ui.has("all-folder-docs"));
    ui.click("all-folder-docs");
    ui.wait("the plan", |ui| ui.has("all-file-docs/plan.md"));
    ui.click("all-file-docs/plan.md");
    ui.wait("the picture", |ui| picture_height(ui).is_some_and(|height| height >= px(100.0)));

    ui.show_chat_for_editing(&chat);
    hub.set_worktree_file("docs/shot.png", read_as_image(&png(4, 300)));
    hub.queue_turn(|mut turn| async move {
        turn.say("done");
    });
    ui.paste_text("first turn");
    ui.press("enter");
    ui.wait_idle_with("the first turn to finish", |text| text.contains("done"));
    ui.click("show-file-tab");
    ui.wait("the picture as it is now", |ui| picture_height(ui).is_some_and(|height| height >= px(300.0)));

    hub.set_worktree_file("docs/shot.png", read_as_image(&png(4, 500)));
    ui.show_chat_for_editing(&chat);
    let done = hub.hold_turn_then_say("second");
    ui.paste_text("second turn");
    ui.press("enter");
    ui.wait("the turn to start", |ui| ui.chat_status() == Some(ChatStatus::Working));
    ui.click("show-file-tab");
    ui.frame();
    assert!(picture_height(&mut ui).is_some_and(|height| height < px(500.0)), "not read until the turn ends");
    done.open();
    ui.wait("the picture once the turn ends", |ui| picture_height(ui).is_some_and(|height| height >= px(500.0)));
}

fn picture_height(ui: &mut Ui<'_>) -> Option<Pixels> {
    let image = ui.shown("linked-image/").into_iter().next()?;
    Some(ui.bounds(image).size.height)
}
