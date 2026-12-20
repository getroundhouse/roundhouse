//! Files deep in the worktree, whose paths are longer than the file tab's bar has room for.

use gpui_kit::px;
use look::Region;
use protocol::model::{CommitId, FileContents, GitDiff, SessionStatus, WorktreeFiles};
use test_hub::TestHub;

use super::super::steps::Target;
use super::super::worktree::{SHOT_HEIGHT, png};
use super::super::{patch, pictures};
use super::common::{SELECT, page};
use super::{Screen, Step, worlds};

const PICTURE: &str = "docs/spec/screens/boards/app/file-bar/desk.pointer.wide/when-the-path-is-longer-than-the-bar/an-image-deep-in-the-worktree.png";
const PICTURES: &str =
    "all-folder-docs/spec/screens/boards/app/file-bar/desk.pointer.wide/when-the-path-is-longer-than-the-bar";
const SOURCE: &str = "crates/client-ui/src/review/one_file/reading/whole_file_layout_with_context.rs";
const NOTES: &str = ".context/research/file-bar/notes-on-what-gives-way-in-a-narrow-bar.md";
const NOTED: &str = "all-folder-.context/research/file-bar";

const WIDE: Step = Step::WindowWidth(px(1728.0));
const DESK: Step = Step::WindowWidth(px(1440.0));
const NARROW: Step = Step::WindowWidth(px(1100.0));
const ON_THE_BAR: Step = Step::Point(Region::FileBar.id());
const FILE: Step = Step::Click("show-current-file");
const LINES: Step = Step::WaitFor("file-lines");

pub(super) const EXAMPLES: &[Screen] = &[
    page(
        "bar-image-file",
        deep,
        &[SELECT, Step::AllFiles, Step::Click(PICTURES), Step::ViewFile(PICTURE), WIDE, ON_THE_BAR],
    ),
    page("bar-image-diff", deep, &[SELECT, Step::OpenFile(PICTURE), WIDE, ON_THE_BAR]),
    page("bar-text-file", deep, &[SELECT, Step::OpenFile(SOURCE), FILE, LINES, WIDE, ON_THE_BAR]),
    page("bar-text-diff", deep, &[SELECT, Step::OpenFile(SOURCE), WIDE, ON_THE_BAR]),
    page(
        "bar-image-desk",
        deep,
        &[SELECT, Step::AllFiles, Step::Click(PICTURES), Step::ViewFile(PICTURE), DESK, ON_THE_BAR],
    ),
    page(
        "bar-image-narrow",
        deep,
        &[SELECT, Step::AllFiles, Step::Click(PICTURES), Step::ViewFile(PICTURE), NARROW, ON_THE_BAR],
    ),
    page(
        "bar-path-whole",
        deep,
        &[
            SELECT,
            Step::OpenFile(SOURCE),
            FILE,
            LINES,
            WIDE,
            Step::Hover { on: Target::Id("file-path"), shows: Region::FilePath.id() },
        ],
    ),
    page("bar-ignored", deep, &[SELECT, Step::AllFiles, Step::Click(NOTED), Step::ViewFile(NOTES), WIDE, ON_THE_BAR]),
];

const BEFORE: &str = "pub fn rows(lines: usize, context: usize) -> usize {
    lines + context
}
";

fn deep() -> TestHub {
    let hub = TestHub::new();
    let focus = worlds::sidebar(&hub);
    hub.chat(&focus, SessionStatus::Idle, vec![]);
    hub.set_worktree(WorktreeFiles {
        paths: [PICTURE, SOURCE, NOTES].map(String::from).to_vec(),
        folders: vec![],
        truncated: false,
    });
    hub.set_base_file(PICTURE, png(pictures::badge(SHOT_HEIGHT, true)));
    hub.set_worktree_file(PICTURE, png(pictures::badge(SHOT_HEIGHT, false)));
    hub.set_base_file(SOURCE, FileContents::Text { text: BEFORE.into(), version: None });
    hub.update_all_files(|files| {
        files.worktree_texts.write(SOURCE, &BEFORE.replace("lines + context", "lines + context * 2"));
        files.worktree_texts.write(NOTES, "# What gives way\n\nThe folders shorten first.\n");
        files.ignored_files.insert(NOTES.into());
    });
    let patch = format!(
        "diff --git a/{PICTURE} b/{PICTURE}\nindex 7c1d2e3..8f4a5b6 100644\nBinary files a/{PICTURE} and b/{PICTURE} differ\n\
         diff --git a/{SOURCE} b/{SOURCE}\nindex 1a2b3c4..5d6e7f8 100644\n--- a/{SOURCE}\n+++ b/{SOURCE}\n@@ -1,3 +1,3 @@\n \
         pub fn rows(lines: usize, context: usize) -> usize {{\n-    lines + context\n+    lines + context * 2\n }}\n"
    );
    hub.set_diff(&focus, GitDiff { base_commit: CommitId::from(patch::BASE_COMMIT), patch, truncated: false });
    hub
}
