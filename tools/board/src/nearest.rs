/// At most this many are suggested.
const SUGGESTED: usize = 3;

/// The names a misspelling of `given` could be, nearest first: those a few edits from it, ignoring case, so
/// `Search-Field` finds `search-field`.
pub(crate) fn nearest<'a>(given: &str, names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let given = given.to_lowercase();
    // A third of the name's letters, and at least two, so a short name still finds its typos.
    let reach = (given.chars().count() / 3).max(2);
    let mut near: Vec<(usize, &str)> = names
        .into_iter()
        .map(|name| (strsim::levenshtein(&given, &name.to_lowercase()), name))
        .filter(|&(distance, _)| distance <= reach)
        .collect();
    near.sort_unstable();
    near.into_iter().take(SUGGESTED).map(|(_, name)| name.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_names_come_first_and_far_ones_not_at_all() {
        let names = ["row-1", "row-2", "row", "search-field", "palette"];

        assert_eq!(nearest("row2", names), ["row", "row-2", "row-1"]);
        assert_eq!(nearest("Search-Feild", names), ["search-field"]);
        assert_eq!(nearest("background", names), [] as [String; 0]);
    }
}
