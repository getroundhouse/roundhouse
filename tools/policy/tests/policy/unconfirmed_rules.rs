//! A rule an agent writes into the spec waits for the owner's approval in its PR rather than going in marked
//! *Unconfirmed*, as `docs/standards/who-decides.md` says. So no file of the spec gains a mark, and the marks there go
//! as each area is rewritten. A screen's caption isn't counted, since a screen is the design's to confirm. Once a file
//! has no marked rule, a screen it shows says `unconfirmed` in its gallery and not in its caption, so nothing in the
//! file reads as words still to confirm.

use std::collections::BTreeMap;
use std::path::Path;

/// As (file in `docs/spec/`, how many *Unconfirmed* marks its rules have). The number only comes down, and a file not
/// listed has none, on a rule or on a screen's caption.
const MARKED: &[(&str, usize)] = &[
    ("chats.md", 180),
    ("components.md", 84),
    ("diff.md", 28),
    ("diff/lines.md", 1),
    ("files.md", 15),
    ("files/lines.md", 1),
    ("hubs.md", 8),
    ("look.md", 14),
    ("menus.md", 20),
    ("mobile.md", 36),
    ("proposals.md", 27),
    ("settings.md", 138),
    ("sidebar.md", 51),
    ("speed.md", 1),
    ("updates.md", 12),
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

#[test]
fn a_file_with_no_marked_rule_has_no_marked_caption() {
    let spec = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/spec");
    let index = spec_index::read(&spec).unwrap();
    let marked = |screen: &&spec_index::Screen| {
        screen.caption.as_deref().is_some_and(|caption| caption.contains(spec_index::UNCONFIRMED))
    };

    let captions: Vec<String> = index
        .files()
        .filter(|file| !MARKED.iter().any(|(listed, _)| *listed == file.file))
        .flat_map(|file| file.screens().filter(marked).map(|screen| format!("{}: {}", file.file, screen.name.as_str())))
        .collect();

    assert!(
        captions.is_empty(),
        "a screen that isn't confirmed says so where its gallery writes it, as `spec: \"file.md, unconfirmed\"`, and \
         not in its caption, as `docs/spec/README.md` says: {captions:?}"
    );
}
