//! A kept crate's manifest, cut down to the targets whose files the copy keeps, since Cargo refuses a manifest that
//! names a target whose file isn't there.

use std::path::Path;

use toml::{Table, Value};

use crate::error::Error;
use crate::files::CopyPath;

/// Each kind of target a manifest can name in a list of its own, and the folder its file is in when it doesn't say.
/// Not a binary, whose file can be `src/main.rs` too, which the copy never leaves out of a crate it keeps.
const KINDS: [(&str, &str); 3] = [("example", "examples"), ("test", "tests"), ("bench", "benches")];

/// `manifest`, which reads as `parsed` and is the manifest of the crate in `folder`, without the targets whose files
/// aren't in `folder`, or `None` when it names none. It's cut as text, so the rest of it stays as upstream wrote it,
/// and refused unless it then reads as `parsed` with only those targets taken out.
pub(crate) fn targets_cut(
    krate: &CopyPath,
    folder: &Path,
    manifest: &str,
    parsed: &Table,
) -> Result<Option<String>, Error> {
    let mut expected = parsed.clone();
    let mut gone: Vec<(&str, usize)> = Vec::new();
    for (kind, default) in KINDS {
        let Some(Value::Array(targets)) = expected.get_mut(kind) else { continue };
        let mut at = 0;
        targets.retain(|target| {
            let kept = file_there(folder, default, target);
            if !kept {
                gone.push((kind, at));
            }
            at += 1;
            kept
        });
        if targets.is_empty() {
            expected.remove(kind);
        }
    }
    if gone.is_empty() {
        return Ok(None);
    }
    let cut_down = cut_tables(manifest, &gone);
    if cut_down.parse::<Table>().ok() != Some(expected) {
        return Err(Error::TargetsEntangled(krate.clone()));
    }
    Ok(Some(cut_down))
}

/// Whether the file of `target`, a table in the list of a kind whose files are in `default` unless it says, is in
/// `folder`, where Cargo looks for it.
fn file_there(folder: &Path, default: &str, target: &Value) -> bool {
    if let Some(path) = target.get("path").and_then(Value::as_str) {
        return folder.join(path).is_file();
    }
    let Some(name) = target.get("name").and_then(Value::as_str) else { return true };
    let default = folder.join(default);
    default.join(format!("{name}.rs")).is_file() || default.join(name).join("main.rs").is_file()
}

/// `manifest` without the tables `gone` names, as (their kind, which of that kind's tables they are, counted from 0).
/// A table runs from its header to the next, but for the comments just above the next, which are about it.
fn cut_tables(manifest: &str, gone: &[(&str, usize)]) -> String {
    let lines: Vec<&str> = manifest.split_inclusive('\n').collect();
    let header = |line: &str| line.trim_start().starts_with('[');
    let mut seen: Vec<&str> = Vec::new();
    let mut cut = String::new();
    let mut at = 0;
    while at < lines.len() {
        let table = table_of(lines[at]).map(|kind| {
            let index = seen.iter().filter(|seen| **seen == kind).count();
            seen.push(kind);
            (kind, index)
        });
        if !table.is_some_and(|table| gone.contains(&table)) {
            cut += lines[at];
            at += 1;
            continue;
        }
        let mut end = at + 1;
        while end < lines.len() && !header(lines[end]) {
            end += 1;
        }
        if end < lines.len() {
            while end > at + 1 && lines[end - 1].trim_start().starts_with('#') {
                end -= 1;
            }
        }
        at = end;
    }
    cut
}

/// The kind of target `line` is the header of a table of, as `[[test]]` is one of a test.
fn table_of(line: &str) -> Option<&'static str> {
    let inside = line.trim().strip_prefix("[[")?.split("]]").next()?.trim();
    KINDS.into_iter().map(|(kind, _)| kind).find(|kind| *kind == inside)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_goes_with_its_lines_and_the_next_keeps_its_comments() {
        let manifest = "[package]\nname = \"kit\"\n\n[[test]]\nname = \"ui\"\n\n[[test]]\nname = \"rendering\"\n\
                        # Needs Metal.\ntest = false\n\n# The next one.\n[[test]]\nname = \"shutdown\"\n";

        let cut = cut_tables(manifest, &[("test", 1)]);

        assert_eq!(
            cut,
            "[package]\nname = \"kit\"\n\n[[test]]\nname = \"ui\"\n\n# The next one.\n[[test]]\nname = \"shutdown\"\n"
        );
    }
}
