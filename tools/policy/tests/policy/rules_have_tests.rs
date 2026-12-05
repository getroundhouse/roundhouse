//! A rule of the spec has a test that names it, as `docs/spec/README.md` says, since the spec leaves a rule's detail to
//! its tests. So a rule nothing holds shows here, and not when its detail has already been lost. A file shows only a
//! few pictures, too, since the rest are the gallery's, and each of those names the rule it's of.

use std::path::Path;

/// The files written before a rule's tests named it. One comes off as its area is rewritten, and a file not listed has
/// a test for each of its rules.
const NOT_YET: &[&str] = &[
    "chats.md",
    "components.md",
    "diff.md",
    "files.md",
    "home.md",
    "hubs.md",
    "look.md",
    "menus.md",
    "mobile.md",
    "proposals.md",
    "settings.md",
    "sidebar.md",
    "speed.md",
    "updates.md",
    "window.md",
    "workspaces.md",
];

/// The most pictures a file shows.
const MAX_PICTURES: usize = 3;

/// As (file, rule's slug): the rules only a person can check, such as one about a permission the system asks them for.
/// Each says beside it here how it's checked.
const BY_HAND: &[(&str, &str)] = &[];

#[test]
fn every_rule_of_the_spec_has_a_test_that_names_it() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut index = spec_index::read(&repo.join("docs/spec")).unwrap();
    index.link(spec_index::linked_tests(&repo).unwrap()).unwrap();
    assert!(index.files().count() > 10, "found only {} files, so this isn't reading the spec", index.files().count());
    let lacking = |file: &str| -> Vec<&str> {
        let blocks = index.files().filter(|listed| listed.file == file).flat_map(spec_index::Area::blocks);
        blocks.filter(|block| block.lacks_a_test()).filter_map(|block| block.slug.as_deref()).collect()
    };
    let by_hand = |file: &str, rule: &str| BY_HAND.contains(&(file, rule));

    let untested: Vec<_> = index
        .files()
        .filter(|file| !NOT_YET.contains(&file.file.as_str()))
        .flat_map(|file| lacking(&file.file).into_iter().map(|rule| (file.file.as_str(), rule)))
        .filter(|(file, rule)| !by_hand(file, rule))
        .collect();
    assert!(
        untested.is_empty(),
        "no test names these rules. Name each with `#[spec(file, rule)]` on the test that holds it, as \
         `docs/standards/testing.md` says, writing the test if there's none: {untested:?}"
    );

    let rewritten: Vec<_> = NOT_YET.iter().filter(|file| lacking(file).is_empty()).collect();
    assert!(rewritten.is_empty(), "gone, or every rule has a test now, so take these off `NOT_YET`: {rewritten:?}");
    let checked: Vec<_> = BY_HAND.iter().filter(|(file, rule)| !lacking(file).contains(rule)).collect();
    assert!(checked.is_empty(), "gone, or a test names it now, so take these off `BY_HAND`: {checked:?}");
}

#[test]
fn a_file_of_the_spec_shows_only_a_few_pictures() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let index = spec_index::read(&repo.join("docs/spec")).unwrap();

    let over: Vec<_> = index
        .files()
        .filter(|file| !NOT_YET.contains(&file.file.as_str()))
        .map(|file| (file.file.as_str(), file.screens().count()))
        .filter(|(_, shown)| *shown > MAX_PICTURES)
        .collect();

    assert!(
        over.is_empty(),
        "these show more than {MAX_PICTURES} pictures. Keep those that say what the feature is, and have each of the \
         rest name the rule it's of where its gallery writes it, as `docs/spec/README.md` says: {over:?}"
    );
}
