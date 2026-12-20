use super::TranscriptQuery;
use crate::find::{Needle, NeedleError};

fn query(text: &str) -> TranscriptQuery {
    TranscriptQuery::new(text).unwrap()
}

fn highlighted<'a>(search: &TranscriptQuery, text: &'a str) -> Vec<&'a str> {
    search.highlights(text).into_iter().map(|r| &text[r]).collect()
}

#[test]
fn phrases_beat_nearby_words_then_distant_words_then_typos() {
    let search = query("MCP hub");
    let texts = ["MCP hub", "Hub’s MCP", "MCP running in the local hub", "MPC hub"];
    let ranks = texts.map(|text| search.in_message(text).unwrap().rank);
    assert!(ranks.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(search.in_message("The hub").is_none());
    let text = "MCP is far from the other words, but the hub runs MCP here";
    assert_eq!(&text[search.in_message(text).unwrap().span], "hub runs MCP");
    assert_eq!(highlighted(&search, "Hub’s MPC"), ["Hub", "MPC"]);
    assert_eq!(highlighted(&search, "MCP Hub"), ["MCP Hub"]);
}

#[test]
fn short_words_in_a_multi_word_search_need_both_boundaries_even_in_a_phrase() {
    let search = query("MCP hub");
    for text in ["GitHub MCP", "MCP hubs", "xMCP hub", "MCP hub2", "MCPServer on the hub"] {
        assert!(search.in_message(text).is_none(), "{text}");
    }
    for text in ["MCP-hub", "mcp_hub", "hub’s MCP", "MCP on GitHub and the hbu"] {
        assert!(search.in_message(text).is_some(), "{text}");
    }
    assert_eq!(highlighted(&search, "MCP on GitHub and the hbu"), ["MCP", "hbu"]);
    assert_eq!(highlighted(&search, "MCP hubs, then MCP hub"), ["MCP hub"]);
    assert!(query("a db").in_message("data db").is_none());
    assert!(query("a db").in_message("a dbs").is_none());
    assert!(query("a db").in_message("A_DB").is_some());
    assert!(query("hub").in_message("GitHub").is_some());
    assert!(query(r#""MCP hub""#).in_message("MCP hubs").is_some());
    assert!(query("MCP side").in_message("sidebar MCP").is_some());
}

#[test]
fn the_first_pass_accepts_reordered_words_but_no_corrections() {
    let typed = query("MCP hub").without_typos();
    assert!(typed.in_message("hub on the MCP server").is_some());
    assert!(typed.in_message("MPC hub").is_none());
    assert_eq!(highlighted(&typed, "MPC hub"), ["hub"]);
    assert!(query("serch").without_typos().in_message("search").is_none());
    assert!(query("serch").in_message("search").is_some());
}

#[test]
fn typos_apply_to_words_and_leave_short_names_numbers_and_punctuation_alone() {
    for (typed, found) in [
        ("mpc", "MCP"),
        ("searhc", "search"),
        ("hbu", "hub"),
        ("serch", "search"),
        ("sied", "side"),
        ("workspce", "workspace"),
        ("transcirpt", "transcript"),
        ("searcch", "search"),
        ("workspaxe", "workspace"),
        ("ÉCOELS", "écoles"),
        ("siedbar", "change_sidebar"),
    ] {
        let q = query(typed);
        assert!(q.in_message(found).is_some(), "{typed}, {found}");
        assert_eq!(q.highlights(found), [q.in_message(found).unwrap().span]);
    }
    for (typed, absent) in [
        ("is", "si"),
        ("hub", "sub"),
        ("123456", "123465"),
        ("a-b", "ab-"),
        ("workspce", "workspaces"),
        ("transcirpt", "transcrip"),
        ("mcp", "mpcode"),
    ] {
        assert!(query(typed).in_message(absent).is_none(), "{typed}, {absent}");
    }
}

#[test]
fn quotes_keep_the_phrase_literal_and_terms_keep_case_insensitive_substrings() {
    let quoted = query(r#""MCP hub""#);
    assert!(quoted.in_message("an mcp HUB.").is_some());
    for text in ["MPC hub", "hub MCP", "MCP on the Hub", "mcp  hub"] {
        assert!(quoted.in_message(text).is_none());
    }
    let q = query("  foo_bar  baz ");
    assert!(q.in_message("BAZ\nfoo_bar_1").is_some());
    assert_eq!(highlighted(&q, "BAZ"), ["BAZ"]);
    assert_eq!(highlighted(&query("abab baba"), "ababa"), ["ababa"]);
    assert!(matches!(TranscriptQuery::new("   "), Err(NeedleError::Empty)));
    assert!(matches!(TranscriptQuery::new(&"x".repeat(Needle::MOST_CHARS + 1)), Err(NeedleError::TooLong)));
}
