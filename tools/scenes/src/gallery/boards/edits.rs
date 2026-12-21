//! Two edits in one chat, but only one change against the base.

use gpui_kit::px;
use look::Region;
use protocol::event::{EventBody, FileChange, Hunk};
use protocol::model::{
    CommentId, CommitId, DiffComment, DiffSide, FileContents, GitDiff, Rev, SessionStatus, Title, WorktreeFiles,
};
use test_hub::TestHub;
use test_hub::events::{changed, edit, first_turn, read_back, read_lines, replied, text, user_prompt};

use super::super::steps::Target;
use super::super::{file_chats, patch};
use super::common::{SELECT, page};
use super::{Screen, Step, worlds};

const PATH: &str = "src/client.rs";
const DESK: Step = Step::WindowWidth(px(1440.0));
const NARROW: Step = Step::WindowWidth(px(480.0));
const CHIP: &str = "call-file/event/7/0";
const HOVER: Step = Step::Hover { on: Target::Id(CHIP), shows: Region::EditPreview.id() };
const OPEN: Step = Step::Click(CHIP);
const DIFF: Step = Step::WaitFor("diff-lines");
const FILE: Step = Step::Click("show-current-file");
const LINES: Step = Step::WaitFor("file-lines");
const SPLIT: Step = Step::Click("diff-split");
const WHOLE: Step = Step::Click("diff-whole-file");
const ARROWS: Step = Step::RestPointer("diff-whole-file");
const COPY: Step = Step::Point(Region::FileBar.id());
const OPTIONS: Step = Step::Click("view-options");
const AWAY: Step = Step::MoveAway;

pub(super) const EXAMPLES: &[Screen] = &[
    page("edit-at-rest", example, &[SELECT, DESK, AWAY]),
    page("edit-in-chat", example, &[SELECT, DESK, HOVER]),
    page(
        "edit-row",
        example,
        &[SELECT, DESK, Step::Hover { on: Target::Label("Edit"), shows: Region::EditPreview.id() }],
    ),
    page("edit-found", example, &[SELECT, DESK, Step::Click("call/event/10/0"), Step::Find("20"), AWAY]),
    page("edit-large", large, &[SELECT, DESK, HOVER]),
    page(
        "edit-scrolled",
        large,
        &[
            SELECT,
            DESK,
            HOVER,
            Step::Point(Region::EditPreview.id()),
            Step::WheelDown(Region::EditPreview.id(), px(160.0)),
        ],
    ),
    page("edit-expanded", large, &[SELECT, DESK, Step::Open("Edit")]),
    page("edit-diff", example, &[SELECT, DESK, OPEN, DIFF, AWAY]),
    page("edit-file", example, &[SELECT, DESK, OPEN, DIFF, FILE, LINES, AWAY]),
    page("edit-show-lines", example, &[SELECT, DESK, OPEN, DIFF, ARROWS]),
    page("edit-fold-lines", example, &[SELECT, DESK, OPEN, DIFF, SPLIT, WHOLE, AWAY, ARROWS]),
    page("edit-copy", example, &[SELECT, DESK, OPEN, DIFF, COPY]),
    page("edit-split", example, &[SELECT, DESK, OPEN, DIFF, SPLIT, AWAY]),
    page("edit-split-context", example, &[SELECT, DESK, OPEN, DIFF, SPLIT, WHOLE, AWAY]),
    page("edit-context", example, &[SELECT, DESK, OPEN, DIFF, WHOLE, AWAY]),
    page("edit-markdown", worlds::diff, &[SELECT, Step::OpenFile(patch::SPEC), DESK, AWAY]),
    page(
        "edit-rendered",
        worlds::diff,
        &[SELECT, Step::OpenFile(patch::SPEC), Step::Click("diff-rendered"), DESK, AWAY],
    ),
    page("edit-diff-options", example, &[SELECT, DESK, OPEN, DIFF, OPTIONS]),
    page("edit-file-options", example, &[SELECT, DESK, OPEN, DIFF, FILE, LINES, OPTIONS]),
    page("edit-narrow-chat", example, &[SELECT, NARROW, HOVER]),
    page("edit-narrow", example, &[SELECT, DESK, OPEN, DIFF, NARROW, COPY]),
    page("edit-top", early, &[SELECT, DESK, EARLY]),
    page("edit-narrow-top", early, &[SELECT, NARROW, EARLY]),
    page("edit-deleted-split", deleted, &[SELECT, Step::OpenFile(PATH), SPLIT, DESK, AWAY]),
    page("edit-deleted", deleted, &[SELECT, Step::OpenFile(PATH), DESK, AWAY]),
    page(
        "edit-unchanged",
        reverted,
        &[SELECT, Step::AllFiles, Step::Click("all-folder-src"), Step::ViewFile(PATH), DESK, AWAY],
    ),
    page("edit-reverted", reverted, &[SELECT, DESK, OPEN, Step::FileShown(PATH), AWAY]),
    page(
        "edit-ignored",
        ignored,
        &[SELECT, DESK, Step::Click(NOTED), Step::FileShown(NOTES), Step::WaitFor("file-ignored"), AWAY],
    ),
];

const EARLY: Step = Step::Hover { on: Target::Id("call-file/event/3/0"), shows: Region::EditPreview.id() };
const NOTES: &str = ".context/slow-uploads.txt";
const NOTED: &str = "call-file/event/4/0";

fn example() -> TestHub {
    workspace(change_patch(), conversation())
}

fn reverted() -> TestHub {
    workspace(String::new(), conversation())
}

/// An edit to a file git ignores, which the workspace's diff never has, beside a change it does have.
fn ignored() -> TestHub {
    let timings = ["Slow uploads, 40 MB at 2 Mbit/s", "", "first run   19 s", "second run  21 s", "slowest     21 s"];
    let hunk =
        file_chats::hunk(4, 4, &[" second run  21 s", "-slowest     21 s", "+third run   24 s", "+slowest     24 s"]);
    let reply = "The third run took 24 seconds, which is the slowest so far.";
    let mut events = first_turn(
        user_prompt("Run the slow upload once more and add it to your notes."),
        [text("ran", "The third run took 24 seconds. I’ll add it to the timings.")],
    );
    events.extend([
        edit("note", "note", NOTES, "slowest     21 s", "third run   24 s\nslowest     24 s"),
        changed("note", NOTES, FileChange::Changed { hunks: vec![hunk] }),
        text("answer", reply),
        replied(reply, 21, 0.05),
    ]);
    let hub = workspace(change_patch(), events);
    let noted = format!("{}\nthird run   24 s\nslowest     24 s\n", timings[..4].join("\n"));
    hub.update_all_files(|files| {
        files.worktree_texts.write(NOTES, &noted);
        files.ignored_files.insert(NOTES.into());
    });
    hub
}

fn deleted() -> TestHub {
    let hub = TestHub::new();
    let focus = worlds::sidebar(&hub);
    hub.chat(&focus, SessionStatus::Idle, vec![]);
    let removed = BASE.lines().collect::<Vec<_>>().join("\n-");
    let patch = format!(
        "diff --git a/{PATH} b/{PATH}\ndeleted file mode 100644\n--- a/{PATH}\n+++ /dev/null\n@@ -1,17 +0,0 @@\n-{removed}\n"
    );
    hub.set_diff(&focus, GitDiff { base_commit: CommitId::from(patch::BASE_COMMIT), patch, truncated: false });
    hub.set_base_file(PATH, FileContents::Text { text: BASE.into(), version: None });
    hub
}

fn workspace(patch: String, did: Vec<EventBody>) -> TestHub {
    let hub = TestHub::new();
    let focus = worlds::sidebar(&hub);
    hub.update_workspace(&focus, |ws| {
        ws.title = Title::tidied("Allow slow uploads");
        ws.branch = "upload-timeout".into();
    });
    hub.chat(&focus, SessionStatus::Idle, did);
    hub.set_worktree(WorktreeFiles {
        paths: ["src/client.rs", "src/lib.rs", "Cargo.toml", "README.md"].map(String::from).to_vec(),
        folders: vec![],
        truncated: false,
    });
    let changed = !patch.is_empty();
    let current = if changed { BASE.replace("secs(10)", "secs(30)") } else { BASE.to_string() };
    hub.update_all_files(|files| files.worktree_texts.write(PATH, &current));
    hub.set_diff(&focus, GitDiff { base_commit: CommitId::from(patch::BASE_COMMIT), patch, truncated: false });
    if changed {
        hub.set_base_file(PATH, FileContents::Text { text: BASE.to_string(), version: None });
        hub.add_comment(&DiffComment {
            id: CommentId::from("timeout"),
            workspace_id: focus,
            path: PATH.into(),
            side: DiffSide::New,
            line: 9,
            range: None,
            text: "Does this also change how long we wait for a connection?".into(),
            created_at_ms: 0,
            rev: Rev::default(),
        });
    }
    hub
}

fn conversation() -> Vec<EventBody> {
    let reply =
        "[client.rs](src/client.rs:9) now allows 30 seconds per upload. The connection timeout stays at 5 seconds.";
    let mut events = introduction();
    events.extend(change("double", 10, 20));
    events.push(text("again", "The slowest upload took 24 seconds. I’ll give it 30 seconds to leave some room."));
    events.extend(change("raise", 20, 30));
    events.extend([text("answer", reply), replied(reply, 48, 0.12)]);
    events
}

fn introduction() -> Vec<EventBody> {
    first_turn(
        user_prompt("Large uploads time out on slow connections. Can you give them a little longer?"),
        [
            text("read", "I’ll check where the client sets its timeouts."),
            read_lines("client", "open", PATH, 6, 7),
            read_back("open", 6, &BASE.lines().skip(5).take(7).collect::<Vec<_>>().join("\n")),
            text("first", "The request expires after 10 seconds. I’ll double that and try the slow upload test."),
        ],
    )
}

fn early() -> TestHub {
    let events = first_turn(user_prompt("Allow slower uploads."), with_test());
    worlds::chat_world(SessionStatus::Idle, events)
}

fn large() -> TestHub {
    let mut events = introduction();
    events.extend(with_test());
    worlds::chat_world(SessionStatus::Idle, events)
}

fn with_test() -> [EventBody; 2] {
    let test = [
        "     #[test]",
        "     fn slow_upload() {",
        "         let client = upload_client().unwrap();",
        "-        assert!(upload(&client, 9).is_ok());",
        "+        assert!(upload(&client, 24).is_ok());",
        "+        assert!(upload(&client, 31).is_err());",
        "     }",
    ];
    let hunks = vec![timeout(10, 30), file_chats::hunk(46, 46, &test)];
    [edit("both", "both", PATH, "10", "30"), changed("both", PATH, FileChange::Changed { hunks })]
}

fn change(id: &str, before: u8, after: u8) -> [EventBody; 2] {
    let hunks = vec![timeout(before, after)];
    [edit(id, id, PATH, &before.to_string(), &after.to_string()), changed(id, PATH, FileChange::Changed { hunks })]
}

fn timeout(before: u8, after: u8) -> Hunk {
    let line = |n| format!("        .timeout(Duration::from_secs({n}))");
    let lines = [
        "         .connect_timeout(CONNECT_TIMEOUT)",
        &format!("-{}", line(before)),
        &format!("+{}", line(after)),
        "         .build()",
    ];
    file_chats::hunk(8, 8, &lines)
}

const BASE: &str = "use std::time::Duration;
use reqwest::Client;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

pub fn upload_client() -> reqwest::Result<Client> {
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(Duration::from_secs(10))
        .build()
}

pub fn status_client() -> reqwest::Result<Client> {
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
}
";

// Three lines of context on either side of line 9.
fn change_patch() -> String {
    let mut patch = format!(
        "diff --git a/{PATH} b/{PATH}\nindex 1a2b3c4..5d6e7f8 100644\n--- a/{PATH}\n+++ b/{PATH}\n@@ -6,7 +6,7 @@\n"
    );
    for line in BASE.lines().skip(5).take(7) {
        if line.contains("secs(10)") {
            patch.push('-');
            patch.push_str(line);
            patch.push_str("\n+");
            patch.push_str(&line.replace("secs(10)", "secs(30)"));
        } else {
            patch.push(' ');
            patch.push_str(line);
        }
        patch.push('\n');
    }
    patch
}
