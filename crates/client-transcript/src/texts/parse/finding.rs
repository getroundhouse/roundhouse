use ::transcript::markdown::{images_apart, visit};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{Config, RngSeed};
use protocol::find::Needle;

use super::{ATOM, Leaf, Taken, leaves, parse};

const CHIPS: Taken = Taken::Agent { file_chips: true };

fn searched(source: &str) -> Vec<String> {
    let mut seen = Vec::new();
    visit(source, &mut |leaf| seen.push(leaf.to_owned()));
    seen
}

fn drawn(source: &str, taken: Taken) -> Vec<String> {
    let drawn = parse(images_apart(source).into_owned(), taken);
    drawn.leaves.iter().map(|leaf| leaf.said().into_owned()).collect()
}

#[test]
fn a_text_the_parser_panics_on_is_read_as_it_is_written() {
    let panics = "a\n===\n---\nb\n===";
    let with_images = format!("![Before](before.png)\n![After](after.png)\n\n{panics}");

    assert_eq!(searched(panics), [panics]);
    let read = std::panic::catch_unwind(|| leaves(panics));
    let apart = std::panic::catch_unwind(|| images_apart(&with_images).into_owned());

    let read = read.unwrap_or_else(|_| panic!("the kit's parse panicked"));
    assert_eq!(read.iter().map(Leaf::shows).collect::<Vec<_>>(), [panics], "the kit's parse");
    let apart = apart.unwrap_or_else(|_| panic!("finding the images written one after another panicked"));
    assert_eq!(apart, with_images, "finding the images written one after another");
}

#[test]
fn find_reads_each_leaf_as_the_renderer_highlights_it() {
    for source in [
        "# One *heading*\n\n> - [x] A **bold** _list_\n> - ~~crossed~~ out",
        "See [the **docs**](https://example.org) here and [one][r].\n\n[r]: docs.md",
        "Read [notes](notes.md) and [the\nfix](https://github.com/o/r/pull/12).",
        "See [`two  spaces`](notes.md), [#3][issue] and [this **chat**](roundhouse://chat/c).\n\n[issue]: https://github.com/o/r/issues/3",
        "See [](file.md), [![badge](b.png)](https://github.com/o/r/pull/1) and ![pic](a.png).",
        "Before [](file.md) after.\n\n[](file.md) after.",
        "Before [ a label ](file.md) after.\n\nBefore [a ](file.md) after.",
        "Before[ a label](file.md) after.\n\nSee [`  leading`](file.md).",
        "**line<br> break**\n\n**line<br>** after\n\n[line<br>](file.md) after",
        "A <q>quote <q>inside</q></q>.\n\n<p>A <q>quote <q>inside</q></q>.</p>",
        "An <q>unfinished quote.\n\nA <q/> tag.",
        "<p>Before <img alt='missing'>after</p>",
        "<p>Before <img src='x'> after</p>",
        "<div><img src='x'></div>",
        "See [](file.md)`  leading` and [end ](file.md)`  leading`.",
        "<br>\n word <!--hidden-->here\n\n<!--hidden-->first<!--hidden--> second",
        "![alone](a.png) ![other](b.png)\n\n**![alone](a.png)**\n\nText ![image][ref] here\n\n[ref]: a.png",
        "| first | last |\n| --- | --- |\n| [cell](file.rs) | *next* | extra |\n| short |\n| | final |",
        "One  \t two\r\nthree  \nfour\\\nfive\n\n漢\n字, あ\nい, 가\n나",
        "A **caf&eacute;** &amp; &#x1F600; `a  &amp; b` and \\*.",
        "One[^NOTE] two.\n\n[^note]: A *footnote*\n\n    More.\n\nAfter.",
        "Indented\n\n    a   b\n\n```rust\nfn main() {}\n```\n\n~~~mermaid\ngraph TD\n~~~",
        "Price $5 and $10, $*x*$, $$a    b$$.\n\n$$\nx + y\n$$",
        "A <em>simple</em> <!-- hidden --> example<br> after <img src='x'>.",
        "<p>Some <strong>HTML</strong> &amp; text<br>here</p><p>next</p>",
        "<ul><li>first</li><li>second</li></ul>\n<pre><code>a  b\n&amp; c\n</code></pre>",
        "<div><title>Title</title><style>p { color: red }</style>Visible</div>",
        "<script>hidden()</script>\n\n<table><tr><td>one</td><td>two</td></tr></table>",
        "a\n===\n---\nb\n===\n\nmore  text",
    ] {
        let found = searched(source);
        for taken in [Taken::Standard, Taken::Prompt, CHIPS] {
            assert_eq!(found, drawn(source, taken), "{taken:?} {source:?}");
        }
    }
}

#[test]
fn neither_a_badge_nor_an_empty_link_makes_its_address_searchable() {
    for source in ["[![badge](b.png)](https://github.com/o/r/pull/1)", "[](hidden.md)"] {
        assert!(searched(source).iter().all(String::is_empty));
        let parsed = parse(source.into(), CHIPS);
        let leaf = &parsed.leaves[0];
        assert_eq!(leaf.shows(), ATOM.to_string());
        assert!(leaf.said().is_empty() || leaf.said() == ATOM.to_string());
        assert!(!leaf.says(0..leaf.shows().len()).unwrap().is_empty());
    }
}

#[test]
fn a_match_inside_a_link_marks_the_chip_and_copy_keeps_its_fallback() {
    let source = "See [`two  words`](f.md) or [](hidden.md).";
    let parsed = parse(source.into(), CHIPS);
    let leaf = &parsed.leaves[0];
    let words = Needle::new("  words").unwrap();
    let found = leaf.found(|said| words.ranges(said).collect());
    assert_eq!(found.len(), 1);
    assert_eq!(&leaf.shows()[found[0].clone()], ATOM.to_string());
    assert_eq!(leaf.says(0..leaf.shows().len()).unwrap(), "See two words or hidden.md.");
    assert_eq!(leaf.said(), "See two  words or .");

    let parsed = parse("Before [](hidden.md) after.".into(), CHIPS);
    let leaf = &parsed.leaves[0];
    let needle = Needle::new("after").unwrap();
    let found = leaf.found(|said| needle.ranges(said).collect());
    assert_eq!(&leaf.shows()[found[0].clone()], "after");
}

const PIECES: &[&str] = &[
    "Some **bold** and `code`",
    "Café &amp; tea",
    " word ",
    "  ",
    "\n",
    "\n\n",
    "\r\n",
    "\\\n",
    "# title\n",
    "- [x] list\n",
    "  - nested\n",
    "> quote\n",
    "[file](file.rs)",
    "[**link**](https://example.org)",
    "![picture](a.png)",
    "_![other](b.png)_",
    "```rust\n",
    "```\n",
    "| a | b |\n",
    "|---|---|\n",
    "A note[^1].",
    "[^1]: Some words.\n",
    "<br>",
    "<!--hidden-->",
    "<b>bold</b>",
    "漢\n字",
    "$2 and $3",
];

proptest! {
    #![proptest_config(Config {
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        ..Config::default()
    })]

    #[test]
    fn find_agrees_with_the_kit_when_blocks_and_styles_meet(pieces in vec(select(PIECES), 1..22)) {
        let source = pieces.concat();
        let found = searched(&source);
        prop_assert_eq!(found, drawn(&source, CHIPS), "{:?}", source);
    }
}
