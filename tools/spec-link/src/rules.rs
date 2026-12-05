use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A file's text, and the slug of each rule in it.
struct Read {
    text: String,
    slugs: Vec<String>,
}

thread_local! {
    /// Each file as it was last read, so a file that many tests link to is parsed once while it's unchanged. The
    /// compiler can keep this between builds, as an editor's does, so a changed file is parsed again.
    static READ: RefCell<HashMap<PathBuf, Read>> = RefCell::new(HashMap::new());
}

/// The slug of each rule in the spec's file at `path`, which the spec calls `file`.
pub(crate) fn slugs(path: &Path, file: &str) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("reading docs/spec/{file}: {error}"))?;
    let kept = READ.with_borrow(|read| read.get(path).filter(|read| read.text == text).map(|read| read.slugs.clone()));
    if let Some(slugs) = kept {
        return Ok(slugs);
    }
    let area = spec_index::area(file, "", &text).map_err(|error| format!("reading docs/spec/{file}: {error:#}"))?;
    let blocks = area.sections.into_iter().flat_map(|section| section.blocks);
    let slugs: Vec<String> = blocks.filter_map(|block| block.slug).collect();
    READ.with_borrow_mut(|read| read.insert(path.to_path_buf(), Read { text, slugs: slugs.clone() }));
    Ok(slugs)
}

/// Whether exactly one of `slugs` is `rule`, and if none is, the nearest, which is likely the rule reworded.
pub(crate) fn find(slugs: &[String], rule: &str) -> Result<(), String> {
    match slugs.iter().filter(|slug| *slug == rule).count() {
        1 => Ok(()),
        0 => Err(match slugs.iter().min_by_key(|slug| strsim::levenshtein(slug, rule)) {
            Some(nearest) => format!("no rule starts with these words. The nearest is \"{nearest}\""),
            None => "no rule starts with these words, and the file has no rules".to_string(),
        }),
        _ => Err("more than one rule starts with these words, so reword one".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::find;

    fn slugs(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_rule_is_found_by_its_slug_alone() {
        let rules = slugs(&["a-call-is-one-line", "a-failure-is-never-hidden"]);

        assert_eq!(find(&rules, "a-failure-is-never-hidden"), Ok(()));
    }

    #[test]
    fn a_rule_not_found_names_the_nearest_which_is_likely_it_reworded() {
        let rules = slugs(&["a-call-is-one-line", "a-failed-call-is-never-hidden"]);

        let error = find(&rules, "a-failure-is-never-hidden").unwrap_err();

        assert!(error.contains("\"a-failed-call-is-never-hidden\""), "{error}");
    }

    #[test]
    fn two_rules_with_the_same_words_are_refused() {
        let rules = slugs(&["a-call-is-one-line", "a-call-is-one-line"]);

        assert!(find(&rules, "a-call-is-one-line").unwrap_err().contains("more than one"));
    }
}
