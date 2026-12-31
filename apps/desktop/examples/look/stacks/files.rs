use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use protocol::model::{CommitId, FileContents, GitDiff, WorktreeFiles};
use test_hub::TestHub;

use super::cases::{Case, TOP};

const SAMPLE: &[(&str, usize, usize)] = &[
    ("apps/desktop/src/checks.rs", 53, 0),
    ("apps/desktop/src/sidebar.rs", 17, 6),
    ("apps/desktop/tests/ui/checks.rs", 32, 0),
    ("apps/desktop/tests/ui/sidebar.rs", 7, 2),
    ("crates/github/src/checks.rs", 45, 0),
    ("crates/github/src/pull_requests.rs", 12, 8),
    ("crates/github/tests/queries.rs", 18, 2),
    ("crates/hub/src/checks/mod.rs", 6, 0),
    ("crates/hub/src/checks/polling.rs", 64, 0),
    ("crates/hub/src/checks/reading.rs", 31, 0),
    ("crates/hub/src/hub.rs", 8, 3),
    ("crates/hub/src/pull_requests.rs", 24, 16),
    ("crates/hub/src/store.rs", 2, 1),
    ("crates/hub/tests/checks.rs", 72, 0),
    ("crates/hub/tests/pull_requests.rs", 17, 9),
    ("crates/protocol/src/checks.rs", 33, 0),
    ("crates/protocol/src/client.rs", 9, 5),
    ("crates/protocol/src/model.rs", 12, 2),
    ("crates/protocol/tests/checks.rs", 21, 0),
    ("crates/worker/src/git.rs", 7, 4),
    ("crates/worker/tests/git.rs", 6, 2),
    ("docs/guide/checks.md", 17, 0),
    ("docs/spec/sidebar.md", 8, 3),
];
const OTHER: &[&str] = &[
    "crates/github/src/auth/status.rs",
    "crates/github/src/api/cache.rs",
    "crates/github/src/branches/reading.rs",
    "crates/github/src/remotes/config.rs",
    "crates/github/src/requests/refresh.rs",
    "crates/github/tests/branches.rs",
    "crates/github/tests/remotes.rs",
    "crates/github/tests/status.rs",
    "crates/hub/src/accounts.rs",
    "crates/hub/src/repositories.rs",
    "crates/protocol/src/repositories.rs",
    "crates/worker/src/branches.rs",
];

type Changes = BTreeMap<&'static str, (usize, usize)>;

fn extra(changes: &mut Changes, number: u8) {
    let n = usize::from(number);
    for i in 0..4 + n % 5 {
        let index = (n + i) % OTHER.len();
        changes.insert(OTHER[index], (6 + (n + i * 11) % 47, (n + i) % 7));
    }
}

fn sample(files: &mut Changes, i: usize) {
    let (path, plus, minus) = SAMPLE[i];
    files.insert(path, (plus, minus));
}

fn changes(case: Case, base: &str, tip: Option<u8>, updated: bool) -> Changes {
    let mut files = Changes::new();
    if base == "HEAD" {
        files.insert(SAMPLE[1].0, (4, 1));
        return files;
    }
    if let Some(first) = case.first() {
        let start = u8::from_str_radix(base, 16).unwrap_or(first - 1);
        for number in start.saturating_add(1)..=tip.unwrap_or_else(|| case.checkout()) {
            match number {
                180..=182 if case == Case::Short => {
                    let index = usize::from(TOP - number);
                    if index == 1 {
                        files.insert(SAMPLE[1].0, (13, 5));
                    } else {
                        sample(&mut files, index);
                    }
                }
                TOP => {
                    sample(&mut files, 0);
                    files.insert(SAMPLE[1].0, (13, 5));
                    sample(&mut files, 2);
                }
                177..=179 => {
                    for i in (usize::from(number - 177)..SAMPLE.len()).step_by(3) {
                        sample(&mut files, i);
                    }
                }
                _ => extra(&mut files, number),
            }
        }
        if tip.is_none() {
            let counts = files.entry(SAMPLE[1].0).or_default();
            counts.0 += 4;
            counts.1 += 1;
        }
    } else {
        let small = case == Case::Small;
        for i in 0..if small { 3 } else { SAMPLE.len() } {
            sample(&mut files, i);
        }
        if (small && base != case.root())
            || (case == Case::Branch && !matches!(base, "checks-api" | "origin/checks-api"))
        {
            extra(&mut files, 172);
        }
    }
    match base {
        "main" if !updated && matches!(case, Case::Folder | Case::Blocked) => extra(&mut files, 161),
        "v1.4.0" | "origin/release" | "release" => extra(&mut files, 164),
        id if id.starts_with("b73d20a") => extra(&mut files, 165),
        "origin/checks-api" => extra(&mut files, 181),
        _ => {}
    }
    files
}

pub(super) fn diff(case: Case, base: &str, tip: Option<u8>, updated: bool) -> GitDiff {
    let mut patch = String::new();
    for (path, (added, removed)) in changes(case, base, tip, updated) {
        writeln!(patch, "diff --git a/{path} b/{path}").unwrap();
        if removed == 0 {
            writeln!(patch, "new file mode 100644\n--- /dev/null").unwrap();
        } else {
            writeln!(patch, "--- a/{path}").unwrap();
        }
        let start = usize::from(removed > 0);
        writeln!(patch, "+++ b/{path}\n@@ -{start},{removed} +1,{added} @@").unwrap();
        for line in contents(path, removed, false).lines() {
            writeln!(patch, "-{line}").unwrap();
        }
        for line in contents(path, added, true).lines() {
            writeln!(patch, "+{line}").unwrap();
        }
    }
    let mut revision = DefaultHasher::new();
    patch.hash(&mut revision);
    let base_commit = CommitId::from(format!("{:040x}", revision.finish()));
    GitDiff { base_commit, patch, truncated: false }
}

pub(super) fn checkout(hub: &TestHub) {
    let mut paths = Vec::new();
    for (path, added, removed) in SAMPLE.iter().copied().chain(OTHER.iter().map(|p| (*p, 24, 3))) {
        paths.push(path.to_owned());
        hub.set_worktree_file(path, FileContents::Text { text: contents(path, added, true), version: None });
        hub.set_base_file(path, FileContents::Text { text: contents(path, removed, false), version: None });
    }
    for (path, text) in [
        ("README.md", "# Checks\n\nA sample project for reviewing pull requests.\n"),
        ("Cargo.toml", "[workspace]\nmembers = [\"apps/desktop\", \"crates/*\"]\n"),
        (".gitignore", "target/\n"),
    ] {
        paths.push(path.to_owned());
        hub.set_worktree_file(path, FileContents::Text { text: text.into(), version: None });
    }
    paths.sort();
    hub.set_worktree(WorktreeFiles { paths, folders: Vec::new(), truncated: false });
}

fn contents(path: &str, count: usize, after: bool) -> String {
    if count == 0 {
        return String::new();
    }
    let names = ["build", "test", "lint", "docs", "format", "gallery", "policy", "bench"];
    let states = if after { ["Passed", "Pending", "Passed", "Failed"] } else { ["Pending"; 4] };
    let mut text = String::new();
    if path.starts_with("docs/") {
        writeln!(text, "# Required checks").unwrap();
        for i in 1..count {
            writeln!(text, "- {} on runner {} · {}", names[i % names.len()], i.div_ceil(8), states[i % 4]).unwrap();
        }
    } else if count == 1 {
        writeln!(text, "pub const REPORT_CHECKS: bool = {after};").unwrap();
    } else {
        writeln!(text, "pub const CHECKS: &[(&str, Status)] = &[").unwrap();
        for i in 0..count - 2 {
            writeln!(text, "    (\"{} / runner {}\", Status::{}),", names[i % names.len()], i / 8 + 1, states[i % 4])
                .unwrap();
        }
        writeln!(text, "];").unwrap();
    }
    text
}
