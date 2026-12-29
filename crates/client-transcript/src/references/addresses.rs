//! An address on github.com names its repository and its number, so nothing's guessed.

use protocol::model::ReferenceAsk;

pub(crate) fn may_link(source: &str) -> bool {
    source.contains("://")
}

/// The issue or pull request a github.com address names, with or without a comment's anchor after it. `None` for any
/// other address.
pub(crate) fn addressed(url: &str) -> Option<ReferenceAsk> {
    ReferenceAsk::github_url(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(ask: &ReferenceAsk) -> (String, u64) {
        (ask.repository.as_str().to_string(), ask.number.get())
    }

    #[test]
    fn an_address_on_github_names_its_issue_or_pull_request() {
        assert_eq!(
            addressed("https://github.com/o/r/pull/12#issuecomment-1").as_ref().map(named),
            Some(("o/r".into(), 12))
        );
        assert_eq!(addressed("https://github.com/o/r/issues/7/").as_ref().map(named), Some(("o/r".into(), 7)));
        for url in [
            "https://github.com/o/r",
            "https://github.com/o/r/blob/main/a.rs",
            "https://github.com/o/r/pull/12/files",
            "https://github.com/o/r/pull/0",
            "https://example.com/o/r/pull/1",
        ] {
            assert_eq!(addressed(url), None, "{url}");
        }
    }

    #[test]
    fn both_roundhouse_and_github_links_reach_the_parser() {
        assert!(may_link("See [a chat](roundhouse://chat/a)."));
        assert!(may_link("See [#12](https://github.com/o/r/pull/12)."));
        assert!(!may_link("Fixed in #12."));
    }
}
