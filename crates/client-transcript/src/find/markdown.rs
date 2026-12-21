use ::transcript::markdown::visit;

use super::Pattern;

pub(crate) fn count(needle: &dyn Pattern, source: &str) -> usize {
    let mut count = 0;
    visit(source, &mut |leaf| count += needle.count(leaf));
    count
}

#[cfg(test)]
mod tests {
    use protocol::find::Needle;

    use super::*;

    fn needle(query: &str) -> Needle {
        Needle::new(query).unwrap()
    }

    #[test]
    fn markdown_is_found_as_it_renders() {
        assert_eq!(count(&needle("parser is"), "The **parser** is _fixed_"), 1);
        assert_eq!(count(&needle("run cargo"), "Run `cargo test`"), 1);
        assert_eq!(count(&needle("see the docs"), "See [the docs](https://example.com)"), 1);
        assert_eq!(count(&needle("café"), "caf&eacute;"), 1);
        assert_eq!(count(&needle("漢字"), "漢\n字"), 1);
        assert_eq!(count(&needle("example.com"), "See [the docs](https://example.com)"), 0, "not a link's address");
        assert_eq!(count(&needle("**"), "**bold**"), 0, "nor what marks it");
        assert_eq!(count(&needle("cell"), "| a cell | another cell |\n|---|---|\n| cell | x |"), 3);
        assert_eq!(count(&needle("item"), "- an item\n- another item\n\n```\nitem\n```"), 3);
    }

    #[test]
    fn a_match_cannot_cross_a_paragraph_a_cell_or_a_code_block() {
        for source in ["one\n\ntwo", "| one | two |\n|---|---|", "one\n\n```\ntwo\n```", "- one\n- two"] {
            for query in ["onetwo", "one two", "one\ntwo"] {
                assert_eq!(count(&needle(query), source), 0, "{query:?} in {source:?}");
            }
        }
    }

    #[test]
    fn a_needle_across_an_image_is_not_found() {
        assert_eq!(count(&needle("before after"), "before ![a picture](a.png)after"), 0);
        assert_eq!(
            count(&needle("before after"), "before ![a picture](a.png)after, and before after"),
            1,
            "only after"
        );
    }
}
