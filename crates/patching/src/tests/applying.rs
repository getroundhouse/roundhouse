use protocol::model::TextHash;

use crate::{Applied, NotApplied, Patch};

const SEVEN: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";
/// Makes the fourth of `SEVEN`'s lines `4`, with three lines either side.
const FOUR: &str = "@@ -1,7 +1,7 @@\n one\n two\n three\n-four\n+4\n five\n six\n seven\n";
const SEVEN_WITH_4: &str = "one\ntwo\nthree\n4\nfive\nsix\nseven\n";

fn applied(patch: &str, text: &str, made_from: &str) -> Result<Applied, NotApplied> {
    Patch::read(patch).unwrap().apply(text, &TextHash::of(made_from))
}

#[test]
fn a_patch_applies_to_the_text_it_was_made_from_as_it_was_made() {
    assert_eq!(applied(FOUR, SEVEN, SEVEN), Ok(Applied::AsMade(SEVEN_WITH_4.to_string())));
}

#[test]
fn a_hunk_applies_over_changes_to_other_lines_wherever_they_moved_it() {
    let above = format!("zero\n{SEVEN}");
    let below = format!("{SEVEN}eight\n");

    assert_eq!(applied(FOUR, &above, SEVEN), Ok(Applied::OverChanges(format!("zero\n{SEVEN_WITH_4}"))));
    assert_eq!(applied(FOUR, &below, SEVEN), Ok(Applied::OverChanges(format!("{SEVEN_WITH_4}eight\n"))));
}

#[test]
fn a_hunk_whose_lines_changed_doesnt_apply() {
    let changed = SEVEN.replace("four", "FOUR");
    let context_changed = SEVEN.replace("six", "SIX");

    assert_eq!(applied(FOUR, &changed, SEVEN), Err(NotApplied::Conflict));
    assert_eq!(applied(FOUR, &context_changed, SEVEN), Err(NotApplied::Conflict), "its context is matched too");
}

#[test]
fn a_patch_sent_again_finds_itself_applied_and_changes_nothing() {
    let over = format!("zero\n{SEVEN_WITH_4}");

    assert_eq!(applied(FOUR, SEVEN_WITH_4, SEVEN), Ok(Applied::AsMade(SEVEN_WITH_4.to_string())));
    assert_eq!(applied(FOUR, &over, SEVEN), Err(NotApplied::Conflict), "not after other changes");
}

/// An agent's change made the hunk's lines as the patch leaves them, a line below where the person changed them, and
/// changed the lines the hunk was made from, so the person's line isn't in the file.
#[test]
fn a_hunk_found_only_as_the_patch_leaves_it_isnt_taken_as_applied() {
    let text = "c\na\nc\nc\nc\nc\nc\na\na\na\na\na\n";
    let mine = "@@ -1,5 +1,5 @@\n c\n-a\n+z\n c\n c\n c\n";
    let theirs = "c\na\nc\nz\nc\nc\nc\na\na\na\na\na\n";

    assert_eq!(Patch::between(text, &text.replacen('a', "z", 1)).unwrap().to_string(), mine, "as it's made");
    assert_eq!(applied(mine, theirs, text), Err(NotApplied::Conflict));
}

/// A hunk with no line after its changes goes only at the end, so a line added at the end isn't put above one another
/// change added there, nor added again.
#[test]
fn a_line_added_at_the_end_is_added_there_once() {
    let eight = "@@ -5,3 +5,4 @@\n five\n six\n seven\n+eight\n";
    let first = applied(eight, &format!("zero\n{SEVEN}"), SEVEN);
    let Ok(Applied::OverChanges(once)) = first.clone() else { panic!("{first:?}") };

    let again = applied(eight, &once, SEVEN);
    let after_the_agent = applied(eight, &format!("{SEVEN}nine\n"), SEVEN);

    assert_eq!(once, format!("zero\n{SEVEN}eight\n"));
    assert_eq!(again, Err(NotApplied::Conflict));
    assert_eq!(after_the_agent, Err(NotApplied::Conflict), "a line added at the end by another stands between");
}

/// Its context keeps a deletion of one of two lines alike from deleting the other too.
#[test]
fn a_line_deleted_beside_one_like_it_is_deleted_once() {
    let text = "a\nb\nc\nx\nx\nd\ne\nf\n";
    let deleted = "@@ -2,7 +2,6 @@\n b\n c\n x\n-x\n d\n e\n f\n";
    let once = "top\na\nb\nc\nx\nd\ne\nf\n";

    assert_eq!(applied(deleted, &format!("top\n{text}"), text), Ok(Applied::OverChanges(once.to_string())));
    assert_eq!(applied(deleted, once, text), Err(NotApplied::Conflict), "and sent again");
}

#[test]
fn a_hunk_at_the_start_of_a_text_stays_there() {
    let shebang = "@@ -1,3 +1,4 @@\n+#!/bin/sh\n one\n two\n three\n";

    assert_eq!(applied(shebang, &format!("zero\n{SEVEN}"), SEVEN), Err(NotApplied::Conflict));
    assert_eq!(
        applied(shebang, &SEVEN.replace("seven", "7"), SEVEN),
        Ok(Applied::OverChanges(format!("#!/bin/sh\n{}", SEVEN.replace("seven", "7"))))
    );
}

/// A hunk with no line after its changes says it ends the text, as one at the end of the file a diff with context
/// gives, so on the text it was made from it has to, as well as over changes.
#[test]
fn a_hunk_that_ends_the_text_applies_only_where_it_does() {
    let changed_at_three = "@@ -2,2 +2,2 @@\n two\n-three\n+3\n";
    let added_at_the_end = "@@ -6,2 +6,3 @@\n six\n seven\n+eight\n";

    assert_eq!(applied(changed_at_three, SEVEN, SEVEN), Err(NotApplied::Unfit));
    assert_eq!(applied(added_at_the_end, SEVEN, SEVEN), Ok(Applied::AsMade(format!("{SEVEN}eight\n"))));
    assert_eq!(applied("@@ -1 +1 @@\n-a\n+b\n", "a\nc\n", "a\nc\n"), Err(NotApplied::Unfit), "with none before either");
}

/// Its lines are found twice, so applying it over another change could change the wrong one.
#[test]
fn a_hunk_found_in_two_places_applies_only_to_the_text_it_was_made_from() {
    let block = "a\nb\nc\nd\ne\nf\ng\nh\n";
    let twice = format!("{block}{block}");
    let second_d = "@@ -9,7 +9,7 @@\n a\n b\n c\n-d\n+D\n e\n f\n g\n";

    let as_made = applied(second_d, &twice, &twice);
    let over = applied(second_d, &format!("top\n{twice}"), &twice);

    assert_eq!(as_made, Ok(Applied::AsMade(format!("{block}{}", block.replace('d', "D")))), "at the line it says");
    assert_eq!(over, Err(NotApplied::Conflict));
}

#[test]
fn a_text_keeps_its_line_endings_and_a_missing_last_one_where_the_patch_doesn_t_change_them() {
    let crlf = "one\r\ntwo\r\nthree\r\n";
    let two = "@@ -1,3 +1,3 @@\n one\r\n-two\r\n+2\r\n three\r\n";
    let unended = "one\ntwo\nthree";
    let two_unended = "@@ -1,3 +1,3 @@\n one\n-two\n+2\n three\n\\ No newline at end of file\n";
    let ending = "@@ -2,2 +2,2 @@\n two\n-three\n\\ No newline at end of file\n+three\n";

    assert_eq!(
        applied(two, &format!("zero\r\n{crlf}"), crlf),
        Ok(Applied::OverChanges("zero\r\none\r\n2\r\nthree\r\n".into()))
    );
    assert_eq!(
        applied(two_unended, &format!("zero\n{unended}"), unended),
        Ok(Applied::OverChanges("zero\none\n2\nthree".into()))
    );
    assert_eq!(applied(ending, unended, unended), Ok(Applied::AsMade("one\ntwo\nthree\n".into())), "unless it does");
    assert_eq!(
        applied(two_unended, "one\ntwo\nthree\n", unended),
        Err(NotApplied::Conflict),
        "a line ending is matched"
    );
    assert_eq!(applied(two, &crlf.replace('\r', ""), crlf), Err(NotApplied::Conflict));
}

#[test]
fn a_patch_that_doesn_t_fit_the_text_it_says_it_was_made_from_is_unfit() {
    let other = SEVEN.replace("four", "FOUR");

    assert_eq!(applied(FOUR, &other, &other), Err(NotApplied::Unfit));
}
