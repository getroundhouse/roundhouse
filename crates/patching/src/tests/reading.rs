use crate::hunk::{Kind, Side};
use crate::{Malformed, Patch, Problem};

fn problem(patch: &str) -> Problem {
    Patch::read(patch).map(|_| ()).unwrap_err().problem
}

#[test]
fn a_patch_reads_as_its_hunks_after_any_of_git_s_lines_for_the_file() {
    let git = "diff --git a/f.rs b/f.rs\nindex 1a2b3c4..5d6e7f8 100644\n--- a/f.rs\n+++ b/f.rs\n@@ -2,3 +2,3 @@ fn main\n x\n-y\n+Y\n w\n@@ -9,2 +9 @@\n v\n-z\n";

    let patch = Patch::read(git).unwrap();

    let sides: Vec<_> =
        patch.hunks.iter().map(|hunk| (hunk.old_at, hunk.side(Side::Old), hunk.side(Side::New))).collect();
    assert_eq!(
        sides,
        [(1, vec!["x\n", "y\n", "w\n"], vec!["x\n", "Y\n", "w\n"]), (8, vec!["v\n", "z\n"], vec!["v\n"])],
        "a count left out is one"
    );
}

#[test]
fn a_removed_line_that_reads_like_a_header_stays_a_line() {
    let patch = Patch::read("@@ -1 +1 @@\n--- a/x\n+++ b/x\n").unwrap();

    let kinds: Vec<_> = patch.hunks[0].lines.iter().map(|line| (line.kind, line.text.as_str())).collect();
    assert_eq!(kinds, [(Kind::Removed, "-- a/x\n"), (Kind::Added, "++ b/x\n")]);
}

#[test]
fn a_patch_that_isn_t_one_file_s_hunks_is_refused() {
    let cases = [
        ("", Problem::NoHunks),
        ("--- a/f\n+++ b/f\n", Problem::NoHunks),
        ("new file mode 100644\n@@ -0,0 +1 @@\n+a\n", Problem::NotAHeader),
        ("@@ -1 +1\n-a\n+b\n", Problem::HunkHeader),
        ("@@ -0,1 +1 @@\n-a\n+b\n", Problem::HunkHeader),
        ("@@ -1,2 +1,2 @@\n a\n-b\n", Problem::ShortHunk),
        ("@@ -1 +1 @@\n*a\n+b\n", Problem::ShortHunk),
        ("@@ -1 +1 @@\né\n+b\n", Problem::ShortHunk),
        ("@@ -1 +1 @@\n-a\n+b", Problem::Unended),
        ("@@ -1,2 +1,2 @@\n a\n b\n", Problem::NoChange),
        ("@@ -5,3 +5,3 @@\n x\n-a\n+b\n y\n@@ -1,3 +1,3 @@\n w\n-c\n+d\n z\n", Problem::Unordered),
        // As `git diff -U0` makes them: a line added after the third, and the third changed.
        ("@@ -3,0 +4 @@\n+x\n", Problem::NoLineBefore),
        ("@@ -3 +3 @@\n-}\n+};\n", Problem::NoLineBefore),
        ("@@ -1 +1 @@\n-a\n+b\n@@ -5,3 +5,3 @@\n c\n-d\n+e\n f\n", Problem::NoLineAfter),
        ("@@ -1,2 +1,2 @@\n-a\n\\ No newline at end of file\n+A\n b\n", Problem::EndBeforeTheEnd),
        ("@@ -1 +1 @@\n\\ No newline at end of file\n-a\n+b\n", Problem::ShortHunk),
    ];

    for (patch, expected) in cases {
        assert_eq!(problem(patch), expected, "{patch:?}");
    }
    let Malformed { line, .. } = Patch::read("@@ -1 +1 @@\n-a\n+b\nmore\n").unwrap_err();
    assert_eq!(line, 4, "it names the line");
}
