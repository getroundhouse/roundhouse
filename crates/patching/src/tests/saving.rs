use protocol::client::ErrorCode;
use protocol::model::{FilePatched, FileVersion, MAX_TEXT_BYTES, TextHash};

use crate::{Found, Saved, save};

const THREE: &str = "one\ntwo\nthree\n";
/// Makes the second of `THREE`'s lines `2`.
const TWO: &str = "@@ -1,3 +1,3 @@\n one\n-two\n+2\n three\n";

fn text(bytes: &[u8]) -> Found<'_> {
    Found::Text { bytes, read_only: false }
}

fn saved(found: Found<'_>, hunks: &str, made_from: &str) -> Result<Saved, (ErrorCode, String)> {
    save("a.txt", found, hunks, &TextHash::of(made_from)).map_err(|e| (e.code, e.message))
}

#[test]
fn a_patch_that_applies_is_written_and_one_that_changes_nothing_or_doesnt_apply_isnt() {
    let changed = THREE.replace("two", "TWO");
    // What the patch makes, by the version a summary gives it.
    let applied = FilePatched::Applied { version: Some(FileVersion::of(b"one\n2\nthree\n")) };

    let cases = [
        (THREE, Some("one\n2\nthree\n"), applied.clone()),
        (&*format!("zero\n{THREE}"), Some("zero\none\n2\nthree\n"), FilePatched::AppliedOverChanges),
        ("one\n2\nthree\n", None, applied),
        (&*changed, None, FilePatched::NotApplied),
    ];

    for (file, write, reply) in cases {
        let write = write.map(str::to_string);
        assert_eq!(saved(text(file.as_bytes()), TWO, THREE), Ok(Saved { reply, write }), "{file:?}");
    }
}

/// Each refusal is worded to follow "Couldn't save: ", with no word of patches.
#[test]
fn a_save_is_refused_unless_the_file_is_utf_8_text_a_read_sends_whole_that_can_be_written() {
    // As big as a read sends, so adding a line makes it bigger.
    let full = format!("{THREE}{}", "x".repeat(usize::try_from(MAX_TEXT_BYTES).unwrap() - THREE.len()));
    let longer = "@@ -1,3 +1,4 @@\n+zero\n one\n two\n three\n";

    let refusals = [
        (saved(Found::TooBig, TWO, THREE), "a.txt is too big to read"),
        (saved(Found::NotText, TWO, THREE), "a.txt isn't text"),
        (saved(text(b"one\ntwo\ncaf\xe9\n"), TWO, THREE), "a.txt isn't UTF-8 text"),
        (saved(Found::Text { bytes: THREE.as_bytes(), read_only: true }, TWO, THREE), "a.txt is read-only"),
        (saved(text(full.as_bytes()), longer, &full), "a.txt would be too big to read once saved"),
        // The file is the text the patch says it was made from, and the hunk isn't where it says.
        (saved(text(b"one\nTWO\nthree\n"), TWO, "one\nTWO\nthree\n"), "the change to a.txt was made wrongly"),
        (saved(text(THREE.as_bytes()), "-two\n+2\n", THREE), "the change to a.txt was made wrongly"),
    ];

    for (refused, said) in refusals {
        assert_eq!(refused, Err((ErrorCode::InvalidRequest, said.to_string())));
    }
}
