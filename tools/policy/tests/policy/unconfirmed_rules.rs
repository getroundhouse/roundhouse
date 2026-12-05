//! A rule an agent writes into the spec waits for the owner's approval in its PR rather than going in marked
//! *Unconfirmed*, as `docs/standards/who-decides.md` says. So no file of the spec gains a mark, and the marks there go
//! as each area is rewritten. A screen's caption isn't counted, since screens are confirmed as their images are.

use std::collections::BTreeMap;
use std::path::Path;

/// As (file in `docs/spec/`, how many *Unconfirmed* marks its rules have). The number only comes down, and a file not
/// listed has none.
const MARKED: &[(&str, usize)] = &[
    ("chats.md", 180),
    ("components.md", 84),
    ("diff.md", 29),
    ("files.md", 16),
    ("home.md", 8),
    ("hubs.md", 8),
    ("look.md", 14),
    ("menus.md", 20),
    ("mobile.md", 36),
    ("proposals.md", 27),
    ("settings.md", 138),
    ("sidebar.md", 51),
    ("speed.md", 1),
    ("updates.md", 26),
    ("window.md", 2),
    ("workspaces.md", 73),
];

#[test]
fn no_rule_of_the_spec_gains_an_unconfirmed_mark() {
    let spec = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/spec");
    let index = spec_index::read(&spec).unwrap();
    let marks: BTreeMap<&str, usize> =
        index.files().map(|file| (file.file.as_str(), file.blocks().map(|block| block.unconfirmed).sum())).collect();
    assert!(marks.len() > 10, "found only {} areas, so this isn't reading the spec", marks.len());
    let allowed = |file: &str| MARKED.iter().find(|(listed, _)| *listed == file).map_or(0, |(_, most)| *most);

    let more: Vec<_> = marks.iter().filter(|(file, count)| **count > allowed(file)).collect();
    assert!(
        more.is_empty(),
        "a rule an agent writes waits for the owner's approval in its PR instead of being marked *Unconfirmed*, as \
         `docs/standards/who-decides.md` says: {more:?}"
    );

    let stale: Vec<_> = MARKED
        .iter()
        .filter(|(file, most)| marks.get(file).copied().unwrap_or(0) < *most)
        .map(|(file, _)| format!("(\"{file}\", {}),", marks.get(file).copied().unwrap_or(0)))
        .collect();
    assert!(stale.is_empty(), "fewer marks now, so lower these in `MARKED`:\n{}", stale.join("\n"));
}
