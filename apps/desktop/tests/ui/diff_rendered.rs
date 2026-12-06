//! A Markdown file's diff, rendered. These open on a fake hub holding a made-up diff and base.

#![cfg(test)]

use std::fmt::Write as _;

use client_core::fake_hub::World;
use desktop::file_diff::{DiffView, FileDiff};
use desktop::shared_choice::OnASwitch as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::model::{CommitId, FileContents, GitDiff, Rev, SessionStatus};

use crate::diff_lines::{BASE, PATCH, changed_on_a_fake_hub, reloading_file_on_a_fake_hub};
use crate::support::{FakeHub, Ui};

const MARKDOWN: &str = "diff --git a/notes.md b/notes.md
index 1a2b3c4..5d6e7f8 100644
--- a/notes.md
+++ b/notes.md
@@ -1,5 +1,5 @@
 # Notes
 
-One.
+One, changed.
 
 The end.
diff --git a/new.md b/new.md
new file mode 100644
index 0000000..9d8c7b6
--- /dev/null
+++ b/new.md
@@ -0,0 +1 @@
+A new file.
";

#[spec_link::spec("diff/views.md", "only-a-markdown-file-shows-rendered-once-both-its-versions-have-been-read-whole")]
#[spec_link::spec(
    "diff/views.md",
    "a-changed-markdown-file-s-diff-can-show-rendered-a-fourth-choice-on-the-switch-so-a-doc-reads-as-it-will-where-it-s-published"
)]
#[gpui_kit::test]
fn a_markdown_file_s_diff_shows_rendered_and_another_file_its_lines(cx: &mut TestAppContext) {
    let notes = "# Notes\n\nOne.\n\nThe end.\n".to_string();
    let (_hub, mut ui, diff, _) =
        changed_on_a_fake_hub(cx, &format!("{MARKDOWN}{PATCH}"), &[("notes.md", notes), ("a.txt", "one\n".into())]);
    let rendered = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, FileDiff::rendered);
    ui.open_diff_of(&diff, "notes.md");
    ui.click(DiffView::Rendered.id());
    ui.wait("the diff, rendered", |ui| rendered(ui).as_deref() == Some("Notes\n\nOne.\n\nOne, changed.\n\nThe end."));

    ui.open_diff_of(&diff, "new.md");
    ui.wait("the file it adds, rendered", |ui| rendered(ui).as_deref() == Some("A new file."));

    ui.open_diff_of(&diff, "notes.md");
    ui.wait("the modified file opened in Rendered", |ui| {
        rendered(ui).as_deref() == Some("Notes\n\nOne.\n\nOne, changed.\n\nThe end.")
    });
    ui.click(DiffView::Unified.id());
    ui.wait("unified sides built after leaving Rendered", |ui| {
        ui.cx.read_entity(&diff.file, |file, _| {
            file.is_ready() && file.shows_line(3).as_deref() == Some("One, changed.")
        })
    });
    ui.click(DiffView::Rendered.id());

    ui.open_diff_of(&diff, "a.txt");
    ui.wait("a file that isn't Markdown", |ui| ui.cx.read_entity(&diff.file, |file, _| file.shows_line(2).is_some()));
    assert!(!ui.has(DiffView::Rendered.id()), "with no view rendered to choose");
    assert_eq!(rendered(&ui), None);
}

/// The file as it was is over the 4 MB the hub sends at once, so it's read a page at a time and never whole.
#[spec_link::spec("diff/views.md", "only-a-markdown-file-shows-rendered-once-both-its-versions-have-been-read-whole")]
#[gpui_kit::test]
fn a_markdown_file_too_big_to_read_whole_says_it_can_t_show_rendered(cx: &mut TestAppContext) {
    let lines = (1..=200_000).fold(String::new(), |mut text, n| {
        let _ = writeln!(text, "Line {n:>20}.");
        text
    });
    let line = |n: u32| format!("Line {n:>20}.");
    let patch = format!(
        "diff --git a/big.md b/big.md\nindex 1111111..2222222 100644\n--- a/big.md\n+++ b/big.md\n@@ -1,3 +1,3 @@\n {}\n-{}\n+Line two.\n {}\n",
        line(1),
        line(2),
        line(3),
    );
    let (_fake, mut ui, diff, _) = reloading_file_on_a_fake_hub(cx, "big.md", lines, vec![("v1", patch)]);
    ui.wait("how many lines it has", |ui| ui.cx.read_entity(&diff.file, |f, _| f.has_read_the_base()));

    ui.click(DiffView::Rendered.id());

    ui.wait("it to say it can't show rendered", |ui| ui.has("not-rendered"));
    assert_eq!(ui.cx.read_entity(&diff.file, FileDiff::rendered), None);
}

#[spec_link::spec("diff/views.md", "only-a-markdown-file-shows-rendered-once-both-its-versions-have-been-read-whole")]
#[gpui_kit::test]
fn comments_don_t_show_on_a_rendered_diff(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    let diff = GitDiff { base_commit: CommitId::from(BASE), patch: MARKDOWN.to_string(), truncated: false };
    world.diffs.insert(workspace.clone(), diff);
    let notes = "# Notes\n\nOne.\n\nThe end.\n".to_string();
    world.base_files.insert("notes.md".to_string(), FileContents::Text { text: notes });
    let comment = protocol::model::DiffComment {
        id: "c1".into(),
        workspace_id: workspace.clone(),
        path: "notes.md".into(),
        side: protocol::model::DiffSide::New,
        line: 3,
        text: "Say more?".into(),
        created_at_ms: 1,
        rev: Rev::new(1),
    };
    world.comments.insert(workspace, vec![comment]);
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "notes.md");
    ui.wait("the comment on its line", |ui| ui.has("edit-c1"));

    ui.click(DiffView::Rendered.id());

    ui.wait("the diff, rendered", |ui| ui.cx.read_entity(&diff.file, FileDiff::rendered).is_some());
    assert!(!ui.has("edit-c1"));
}
