//! What the file tab shows of a file opened from All files that isn't shown as lines alone. The app decides it, so a
//! fake hub holding made-up files will do.

#![cfg(test)]

use client_core::fake_hub::World;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::attachment::{AttachmentBytes, MediaType};
use protocol::model::{FileContents, SessionStatus, WorkspaceId, WorktreeFiles};

use crate::all_files::{LONG, browsing_on_a_fake_hub, rendered, shown_text, viewer};
use crate::support::{FakeHub, Ui};

const NOTES: &str = "# Notes\n\nThe **sidebar** lists them.\n";

const DRAWING: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="4" height="4"/></svg>
"#;

/// Two workspaces whose worktree holds `files`, as (path, what reading it gives), and `gone.txt`, which can't be read.
/// All files shows in the one that shows. Gives the other.
fn holding<'a>(cx: &'a mut TestAppContext, files: Vec<(&str, FileContents)>) -> (FakeHub, Ui<'a>, WorkspaceId) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspaces = ["ledger", "points"].map(|name| world.workspace(&repo, name));
    for workspace in &workspaces {
        world.chat(workspace, SessionStatus::Idle, Vec::new());
    }
    let paths = files.iter().map(|(path, _)| (*path).to_string()).chain(["gone.txt".to_string()]).collect();
    world.worktree = WorktreeFiles { paths, folders: Vec::new(), truncated: false };
    for (path, contents) in files {
        world.worktree_files.insert(path.to_string(), contents);
    }
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    let showing = ui.view().selected().cloned().unwrap();
    let other = workspaces.into_iter().find(|workspace| *workspace != showing).unwrap();
    ui.click("sidebar-tab-all-files");
    ui.wait("All files to list them", |ui| ui.has("all-file-gone.txt"));
    (fake, ui, other)
}

fn text(text: &str) -> FileContents {
    FileContents::Text { text: text.to_string() }
}

fn open(ui: &mut Ui<'_>, path: &str) {
    ui.click(SharedString::from(format!("all-file-{path}")));
}

#[spec_link::spec("files.md", "a-file-that-can-t-be-shown-says-why-in-its-place")]
#[gpui_kit::test]
fn a_file_that_can_t_be_shown_says_why_in_its_place(cx: &mut TestAppContext) {
    let not_an_image = FileContents::Image { media_type: MediaType::Png, data: AttachmentBytes::new(b"PNG?".to_vec()) };
    let (_fake, mut ui, _) = holding(
        cx,
        vec![
            ("app.bin", FileContents::Binary),
            ("big.log", FileContents::TooBig { bytes: 5 * 1024 * 1024 }),
            ("empty.txt", text("")),
            ("broken.png", not_an_image),
        ],
    );

    for (path, said) in [
        ("app.bin", "This file isn't text, so it can't be shown"),
        ("big.log", "This file is too big to show, at 5 MB"),
        ("empty.txt", "This file is empty"),
        ("broken.png", "This image couldn't be read"),
        ("gone.txt", "This file isn't there now"),
    ] {
        open(&mut ui, path);
        ui.wait(said, |ui| ui.cx.read_entity(&viewer(ui), |view, _| view.says_instead()).as_deref() == Some(said));
    }
}

#[spec_link::spec(
    "files.md",
    "a-markdown-file-or-an-svg-drawing-can-show-as-its-source-instead-with-a-switch-at-the-right-end-of-the-file-bar"
)]
#[gpui_kit::test]
fn source_chosen_for_one_file_holds_for_every_markdown_file_and_drawing_in_every_workspace(cx: &mut TestAppContext) {
    let (_fake, mut ui, other) = holding(cx, vec![("notes.md", text(NOTES)), ("logo.svg", text(DRAWING))]);
    let picture = |ui: &mut Ui<'_>| {
        let viewer = viewer(ui);
        ui.cx.update(|cx| viewer.read(cx).shown_image(cx))
    };
    open(&mut ui, "logo.svg");
    ui.wait("the drawing's picture", |ui| picture(ui).is_some());
    open(&mut ui, "notes.md");
    ui.wait("the file, rendered", |ui| rendered(ui).is_some());

    ui.click("file-source");
    open(&mut ui, "logo.svg");
    ui.wait("the drawing's lines", |ui| shown_text(ui).as_deref() == Some(DRAWING));
    let drawn = picture(&mut ui);
    ui.click(SharedString::from(format!("workspace-{other}")));
    ui.wait("the other workspace", |ui| ui.view().selected() == Some(&other) && ui.pane().is_some());
    ui.click("sidebar-tab-all-files");
    ui.wait("its files", |ui| ui.has("all-file-notes.md"));
    open(&mut ui, "notes.md");

    ui.wait("the file's lines", |ui| shown_text(ui).as_deref() == Some(NOTES));
    assert_eq!(drawn, None, "the drawing shows its lines, not its picture");
    assert_eq!(rendered(&ui), None, "and the file in the other workspace its source");
}

/// A Markdown file opens rendered, so a copy has its words and not its marks.
#[spec_link::spec(
    "files/markdown.md",
    "a-markdown-file-shows-rendered-in-a-column-as-wide-as-the-chat-s-as-the-chat-draws-markdown"
)]
#[spec_link::spec(
    "files.md",
    "a-markdown-file-or-an-svg-drawing-can-show-as-its-source-instead-with-a-switch-at-the-right-end-of-the-file-bar"
)]
#[gpui_kit::test]
fn a_markdown_file_opens_rendered_and_source_shows_its_lines(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = browsing_on_a_fake_hub(cx);

    ui.click("all-file-notes.md");
    ui.wait("the file, rendered", |ui| rendered(ui).as_deref() == Some("Notes\n\nThe sidebar lists them."));
    ui.click("file-source");

    assert_eq!(rendered(&ui), None);
    assert_eq!(shown_text(&ui).as_deref(), Some(NOTES));
    ui.click("file-preview");
    ui.wait("the file, rendered again", |ui| rendered(ui).is_some());
}

#[spec_link::spec(
    "files/markdown.md",
    "a-markdown-file-shows-rendered-in-a-column-as-wide-as-the-chat-s-as-the-chat-draws-markdown"
)]
#[gpui_kit::test]
fn a_long_markdown_file_draws_what_s_in_sight_and_copies_all_of_it(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = browsing_on_a_fake_hub(cx);

    ui.click("all-file-long.md");

    let copied = (1..=LONG).map(|ix| format!("Paragraph {ix}.")).collect::<Vec<_>>().join("\n\n");
    ui.wait("the file, rendered", |ui| rendered(ui).is_some_and(|rendered| rendered == copied));
    let shown = ui.texts_shown();
    assert!(shown.contains("Paragraph 1. | Paragraph 2."), "{shown}");
    assert!(!shown.contains(&format!("Paragraph {LONG}.")), "{shown}");
}
