use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::reading::tokens;
use crate::traits::Reach;

/// A component's own values in the design, by the rest of their names, such as `Height` for `key.Height`, at `reach`,
/// for a test in the component's module to hold to its values. `component` is its canvas's name with a small first
/// letter, such as `key` for `Components/Key`, or `listRow` for `Components/ListRow`.
pub(crate) fn of_component(component: &str, reach: Reach) -> BTreeMap<String, String> {
    tokens(component, reach)
}

/// Whether `group` is a component's own values, held by a test of its own: it's named for one of `canvases`, as
/// `of_component` says, and one of `sources` reads it through `of_component`.
pub(super) fn held_by_its_component(group: &str, canvases: &[String], sources: &[String]) -> bool {
    let mut letters = group.chars();
    let first = letters.next().filter(char::is_ascii_lowercase);
    let canvas = first.map(|first| first.to_uppercase().chain(letters).collect::<String>());
    let read = format!("of_component(\"{group}\"");
    canvas.is_some_and(|canvas| canvases.contains(&canvas)) && sources.iter().any(|source| source.contains(&read))
}

/// The names of the canvases in `design/Components/`, one for each of `look`'s components.
pub(super) fn canvases() -> Vec<String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../design/Components");
    let files = fs::read_dir(folder).expect("design/Components").map(|entry| entry.expect("a canvas").path());
    let canvases = files.filter(|path| path.extension().is_some_and(|extension| extension == "bl"));
    canvases.filter_map(|path| Some(path.file_stem()?.to_string_lossy().into_owned())).collect()
}

/// Every source file of `look`'s components, their tests included, which is all of it but this module, whose own tests
/// name groups of their own.
pub(super) fn sources() -> Vec<String> {
    let this = Path::new(file!()).parent().and_then(Path::file_name).expect("this module's folder");
    let mut sources = Vec::new();
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(folder) = folders.pop() {
        for path in fs::read_dir(folder).expect("a folder of look's").map(|entry| entry.expect("a file").path()) {
            if path.is_dir() && path.file_name() != Some(this) {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                sources.push(fs::read_to_string(path).expect("a source file"));
            }
        }
    }
    sources
}
