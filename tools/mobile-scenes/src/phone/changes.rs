use std::fmt::Write as _;

use protocol::model::{CommitId, FileContents, GitDiff};
use test_hub::TestHub;

use super::goal_worlds;
use super::screens::Step::{OpenChat, Tap, Type, WaitFor};
use super::screens::{Hub, Screen};
use super::worlds::FOCUS_ROW;

pub(super) const CHANGES: &[Screen] = &[
    Screen { name: "changes-chat", hub: Hub::Holds(example), steps: &[OpenChat(FOCUS_ROW), WaitFor("changes")] },
    Screen { name: "changes", hub: Hub::Holds(example), steps: &[OpenChat(FOCUS_ROW), Tap("changes")] },
    Screen {
        name: "changes-filtered",
        hub: Hub::Holds(example),
        steps: &[OpenChat(FOCUS_ROW), Tap("changes"), Tap("changes-filter"), Type("sidebar")],
    },
    Screen {
        name: "diff",
        hub: Hub::Holds(example),
        steps: &[OpenChat(FOCUS_ROW), Tap("changes"), Tap("changed-1"), WaitFor("diff-fold-49")],
    },
    Screen {
        name: "diff-context",
        hub: Hub::Holds(example),
        steps: &[OpenChat(FOCUS_ROW), Tap("changes"), Tap("changed-1"), Tap("diff-fold-49")],
    },
    Screen {
        name: "diff-next",
        hub: Hub::Holds(example),
        steps: &[OpenChat(FOCUS_ROW), Tap("changes"), Tap("changed-1"), WaitFor("diff-fold-49"), Tap("Next edit")],
    },
    Screen {
        name: "diff-short",
        hub: Hub::Holds(example),
        steps: &[OpenChat(FOCUS_ROW), Tap("changes"), Tap("changed-0"), WaitFor("diff-lines")],
    },
    Screen {
        name: "diff-binary",
        hub: Hub::Holds(example),
        steps: &[OpenChat(FOCUS_ROW), Tap("changes"), Tap("changed-4"), WaitFor("diff-binary")],
    },
];

const ROW: &str = "apps/desktop/src/sidebar/row.rs";

const PATCH: &str = r#"diff --git a/apps/desktop/src/sidebar/mod.rs b/apps/desktop/src/sidebar/mod.rs
--- a/apps/desktop/src/sidebar/mod.rs
+++ b/apps/desktop/src/sidebar/mod.rs
@@ -1,8 +1,9 @@
 mod branch;
 mod header;
 mod row;
-mod state;
+mod status;
 mod workspace;

+use status::PrBadge;
 use workspace::Workspace;
 use workspace::WorkspaceId;
diff --git a/apps/desktop/src/sidebar/row.rs b/apps/desktop/src/sidebar/row.rs
--- a/apps/desktop/src/sidebar/row.rs
+++ b/apps/desktop/src/sidebar/row.rs
@@ -41,8 +41,9 @@
     let icon = style.icon;
     let gap = style.gap;
     let pad = style.padding;
+    let badge = PrBadge::new(pr);

-    let used = icon + gap;
+    let used = icon + gap + badge.width();
     let room = width.saturating_sub(used + pad);
     let name = branch.fit(room);
     let label = text(name);
@@ -57,7 +58,7 @@
     let row = row.id(id);
     let row = row.on_click(open);

-    row.child(label)
+    row.child(label).child(badge)
 }

 fn icon_for(work: Work) -> Icon {
@@ -79,7 +80,7 @@
     match work {
         Work::Draft => "Draft",
         Work::Open => "Open",
-        Work::Queued => "Open",
+        Work::Queued => "Queued",
         Work::Merged => "Merged",
         Work::Closed => "Closed",
     }
@@ -124,5 +125,9 @@
     let work = Work::Open;
     let row = sidebar.row(work);

-    assert!(row.fits(360));
+    for width in [240, 360] {
+        let view = row.at(width);
+        assert!(view.shows_badge());
+        assert!(view.fits(width));
+    }
 }
@@ -156 +161 @@
-    assert!(hidden);
+    assert!(visible);
diff --git a/apps/desktop/src/sidebar/status.rs b/apps/desktop/src/sidebar/status.rs
new file mode 100644
--- /dev/null
+++ b/apps/desktop/src/sidebar/status.rs
@@ -0,0 +1 @@
+pub struct PrBadge;
diff --git a/apps/desktop/src/sidebar/workspace.rs b/apps/desktop/src/sidebar/workspace.rs
--- a/apps/desktop/src/sidebar/workspace.rs
+++ b/apps/desktop/src/sidebar/workspace.rs
@@ -1 +1 @@
-use state::Status;
+use status::Status;
diff --git a/assets/badge.png b/assets/badge.png
Binary files a/assets/badge.png and b/assets/badge.png differ
"#;

const AROUND: &str = "    let mark = icon_for(work);
    let hint = branch.full_name();
    let label = label.tooltip(hint);

    let row = h_flex()
        .w_full()
        .gap(gap)
        .child(mark);";

/// Fill in the old lines the patch leaves out, including the eight opened in the reader.
#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn base() -> String {
    let files = client_ui::patch::parse(PATCH).unwrap();
    let file = files.iter().find(|f| f.path().as_ref() == ROW).unwrap();
    let mut lines = vec![""; 156];
    for hunk in file.hunks() {
        let first = usize::try_from(hunk.old_start()).unwrap() - 1;
        let kept = hunk.lines().iter().filter(|line| line.kind != client_ui::patch::LineKind::Added);
        for (line, was) in lines[first..].iter_mut().zip(kept) {
            *line = &was.text;
        }
    }
    for (line, was) in lines[48..].iter_mut().zip(AROUND.lines()) {
        *line = was;
    }
    lines.join("\n")
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn example() -> TestHub {
    let hub = goal_worlds::met();
    let workspace = hub.find_workspace("aspen").unwrap();
    hub.update_workspace(&workspace, |w| w.base_ref = Some("main".into()));
    let mut diff = PATCH.to_owned();
    for name in ["feed", "pull_request", "workspaces"] {
        let path = format!("crates/client/src/{name}.rs");
        writeln!(diff, "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-use state::Status;\n+use status::Status;").unwrap();
    }
    for number in 1..=30 {
        let path = format!("tests/cases/branch-{number:02}.txt");
        writeln!(
            diff,
            "diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,40 @@"
        )
        .unwrap();
        diff.push_str(&"+The branch name leaves room for its badge.\n".repeat(40));
    }
    hub.set_base_file(ROW, FileContents::Text { text: base(), version: None });
    hub.set_diff(
        &workspace,
        GitDiff {
            base_commit: CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5"),
            patch: diff,
            truncated: false,
        },
    );
    hub
}
