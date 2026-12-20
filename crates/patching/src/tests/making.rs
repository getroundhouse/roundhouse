use std::time::Instant;

use protocol::model::TextHash;

use crate::{Applied, NotApplied, Patch};

fn made(before: &str, after: &str) -> String {
    Patch::between(before, after).unwrap().to_string()
}

#[test]
fn a_patch_is_written_as_git_writes_a_diff_s_hunks() {
    let seven = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";
    let twelve = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n";

    let near = made(twelve, &twelve.replace("3\n", "three\n").replace("8\n", "eight\n"));
    let apart = made(&format!("{twelve}{twelve}").replace("12\n1\n", "12\none\n"), &format!("{twelve}x\n{twelve}"));

    assert_eq!(
        made(seven, &seven.replace("four", "4")),
        "@@ -1,7 +1,7 @@\n one\n two\n three\n-four\n+4\n five\n six\n seven\n"
    );
    assert_eq!(Patch::between(seven, seven), None);
    assert_eq!(made("a\nb\n", "c\nd\n"), "@@ -1,2 +1,2 @@\n-a\n-b\n+c\n+d\n", "a text rewritten whole");
    assert!(
        near.starts_with("@@ -1,11 +1,11 @@\n") && near.matches("@@").count() == 2,
        "changes 5 lines apart are one hunk: {near}"
    );
    assert_eq!(apart.matches("@@").count(), 2, "{apart}");
}

#[test]
fn a_line_ending_is_part_of_its_line_and_a_missing_last_one_is_said() {
    assert_eq!(made("a\r\nb\r\n", "a\r\nB\r\n"), "@@ -1,2 +1,2 @@\n a\r\n-b\r\n+B\r\n");
    assert_eq!(made("a\nb\n", "a\r\nb\n"), "@@ -1,2 +1,2 @@\n-a\n+a\r\n b\n");
    assert_eq!(
        made("a\nb", "a\nB"),
        "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+B\n\\ No newline at end of file\n"
    );
    assert_eq!(made("a\nb", "a\nb\n"), "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n");
}

/// The hunk's context is widened until it tells the blocks apart, so an agent's change to the line the person changed
/// in one block can't make the hunk apply to the other.
#[test]
fn a_hunk_in_one_of_two_identical_blocks_says_which() {
    let block = "a\nb\nc\nd\ne\nf\ng\nh\n";
    let twice = format!("{block}{block}");
    let second_d = |d: &str| format!("{block}{}", block.replace('d', d));
    let patch = Patch::between(&twice, &second_d("D")).unwrap();
    let applied = |text: &str| patch.apply(text, &TextHash::of(&twice));

    assert_eq!(applied(&format!("top\n{twice}")), Ok(Applied::OverChanges(format!("top\n{}", second_d("D")))));
    assert_eq!(applied(&second_d("X")), Err(NotApplied::Conflict), "the agent changed the same line");
    let first_d = format!("{}{block}", block.replace('d', "D"));
    assert_eq!(applied(&first_d), Ok(Applied::OverChanges(second_d("D").replace("a\nb\nc\nd", "a\nb\nc\nD"))));
}

/// No context tells one of a run of lines alike from another, so the hunk is the whole text, which the end of pins.
/// Sent again after other changes, it's found both as it was and as it leaves the text, so it's refused.
#[test]
fn a_line_added_to_a_run_of_lines_alike_applies_once() {
    let (five, six) = ("x\n".repeat(5), "x\n".repeat(6));
    let patch = Patch::between(&five, &six).unwrap();
    let applied = |text: &str| patch.apply(text, &TextHash::of(&five));

    assert_eq!(applied(&format!("top\n{five}")), Ok(Applied::OverChanges(format!("top\n{six}"))));
    assert_eq!(applied(&format!("top\n{six}")), Err(NotApplied::Conflict));
    assert_eq!(applied(&six), Ok(Applied::AsMade(six.clone())), "sent again with nothing else changed");
}

/// A diff cut short is coarser, and its patch as exact.
#[test]
fn a_diff_cut_short_makes_a_patch_that_makes_the_text() {
    let before = "a\nb\nc\nd\ne\nf\ng\nh\n";
    let after = "a\nB\nc\nd\nE\nf\ng\nH\ni\n";

    let patch = Patch::between_by(before, after, Instant::now()).unwrap();

    assert_eq!(patch.apply(before, &TextHash::of(before)), Ok(Applied::AsMade(after.to_string())));
}

/// At either end of a text, and of an empty one, a patch has no line before its changes or after them, and still reads
/// back and applies.
#[test]
fn a_patch_at_a_text_s_ends_reads_back_and_applies() {
    let pairs =
        [("", "x\n"), ("x\n", ""), ("x", ""), ("", "x"), ("a\nb", "a\nb\nc"), ("a\n", "a\n\n"), ("a\r\n", "a\r")];

    for (before, after) in pairs {
        let patch = Patch::between(before, after).unwrap();

        assert_eq!(Patch::read(&patch.to_string()), Ok(patch.clone()), "{before:?} to {after:?}");
        assert_eq!(patch.apply(before, &TextHash::of(before)), Ok(Applied::AsMade(after.to_string())));
        assert_eq!(patch.apply(after, &TextHash::of(before)), Ok(Applied::AsMade(after.to_string())), "sent again");
    }
}
