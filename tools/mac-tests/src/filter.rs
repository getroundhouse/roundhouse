//! Formats selected test binaries and module prefixes as a nextest filterset.

use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn format(chosen: &BTreeMap<String, BTreeSet<String>>) -> String {
    let terms: Vec<String> = chosen
        .iter()
        .filter_map(|(binary, modules)| {
            if modules.is_empty() {
                return None;
            }
            if modules.contains("") {
                return Some(format!("binary_id(={binary})"));
            }
            // A module that's inside another chosen one is already covered by it.
            let kept: Vec<&str> = modules
                .iter()
                .map(String::as_str)
                .filter(|module| !modules.iter().any(|other| is_ancestor(other, module)))
                .collect();
            Some(format!("(binary_id(={binary}) & test(/^({})::/))", kept.join("|")))
        })
        .collect();
    terms.join(" | ")
}

fn is_ancestor(other: &str, module: &str) -> bool {
    module.strip_prefix(other).is_some_and(|rest| rest.starts_with("::"))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::format;

    #[test]
    fn a_module_inside_another_chosen_one_is_left_to_it() {
        let chosen = BTreeMap::from([
            ("desktop::ui".to_string(), BTreeSet::from([String::new()])),
            (
                "hub".to_string(),
                BTreeSet::from(["updates".to_string(), "watch".to_string(), "watch::system".to_string()]),
            ),
        ]);
        assert_eq!(format(&chosen), "binary_id(=desktop::ui) | (binary_id(=hub) & test(/^(updates|watch)::/))");
    }
}
