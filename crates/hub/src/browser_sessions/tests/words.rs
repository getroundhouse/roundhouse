//! What the browser's tools say, by one rule for every tool.

use browser::{
    Acted, Challenge, Dialog, DialogKind, Direction, Element, ElementNumber, Evaluated, Filled, Load, NotActed,
    Refusal, Scrolled, Showing, TargetId, Unnumbered,
};
use serde_json::json;

use super::super::calls::BrowserCall;
use super::super::summaries::Deed;
use super::super::words::{
    ELEMENTS_CHARS, EVALUATED_CHARS, NOT_SHOWN, TEXT_CHARS, acted, cut, elements, evaluated, filled, not_acted,
    scrolled,
};

/// What these tests' calls are summed up as doesn't matter to them, which `summaries.rs` tests.
fn deed() -> Deed {
    Deed::of(&BrowserCall::Click { element: ElementNumber(1) }, |_| None)
}

fn showing(address: &str) -> Showing {
    Showing { title: "Cables".to_string(), address: address.to_string() }
}

fn loaded(text: &str) -> Acted {
    Acted {
        showing: showing("https://shop.example/search?q=cables"),
        load: Load::NewPage,
        dialog: None,
        challenge: None,
        refused: None,
        text: Some(text.to_string()),
        opened: Vec::new(),
    }
}

fn element(number: u32, role: &str, name: &str) -> Element {
    Element {
        number: ElementNumber(number),
        role: role.to_string(),
        name: name.to_string(),
        value: None,
        states: Vec::new(),
        in_frame: false,
    }
}

#[test]
fn an_action_says_what_loaded_with_the_pages_text_and_what_else_happened() {
    let new_page = acted(&loaded("Cables\n[USB-C cable](/c/1)"), &deed());
    let challenged = acted(
        &Acted {
            challenge: Some(Challenge::StillThere),
            refused: Some(Refusal { status: Some(403) }),
            opened: vec![TargetId("T2".to_string())],
            dialog: Some(Dialog { kind: DialogKind::Confirm, message: "Leave?".to_string() }),
            ..loaded("Checking your browser")
        },
        &deed(),
    );
    let same = acted(&Acted { load: Load::SamePage, text: None, ..loaded("") }, &deed());
    // Just after a load fails, the tab's address is empty.
    let failed = acted(
        &Acted { load: Load::Failed("net::ERR_NAME_NOT_RESOLVED".to_string()), showing: showing(""), ..loaded("") },
        &deed(),
    );
    let file = acted(&Acted { showing: showing("file:///etc/hosts"), ..loaded("127.0.0.1 localhost") }, &deed());

    assert_eq!(
        new_page.text,
        "Loaded \"Cables\" at https://shop.example/search?q=cables.\n\nThe page's text, with each link as [its text](its \
         address). An address that begins with `/` is on the page's site. One that ends with `…` was cut: `snapshot` \
         numbers the link to act on, and `evaluate` reads its whole address.\n\nCables\n[USB-C cable](/c/1)"
    );
    assert!(!new_page.failed);
    for said in [
        "It shows a challenge",
        "The site refused this browser, answering 403.",
        "The page opened tab T2, which `tabs` with `switch` acts on.",
        "The page has a confirmation open, saying \"Leave?\"",
    ] {
        assert!(challenged.text.contains(said), "{said:?} in {}", challenged.text);
    }
    assert_eq!(
        same.text,
        "The tab still shows \"Cables\" at https://shop.example/search?q=cables, and no new page loaded."
    );
    assert_eq!((failed.failed, failed.text.as_str()), (true, "Couldn't load the page: net::ERR_NAME_NOT_RESOLVED."));
    assert_eq!((file.failed, file.text.as_str()), (true, NOT_SHOWN), "nothing of a file of the hub's machine is said");
}

#[test]
fn a_pages_text_over_the_limit_is_cut_where_a_line_ends_saying_how_much_was_left_out() {
    let line = "word ".repeat(19) + "end\n";
    let text = line.repeat(TEXT_CHARS / line.len() + 10);

    let said = acted(&loaded(&text), &deed()).text;
    let (kept, left_out) = cut(&text, TEXT_CHARS);

    assert!(kept.ends_with("end"), "{:?}", &kept[kept.len() - 10..]);
    assert!(kept.chars().count() <= TEXT_CHARS);
    assert_eq!(kept.chars().count() + 1 + left_out, text.chars().count(), "all but the line break cut at");
    assert!(
        said.contains(&format!("[Left out: the last {left_out} of the text's {} characters.", text.chars().count()))
    );
    assert_eq!(cut("short", 10), ("short", 0));
    assert_eq!(cut("one two three", 9), ("one two", 5), "where a word ends, if no line does");
    assert_eq!(cut("a bcdefghijklmnop", 9), ("a bcdefgh", 8), "in a word, rather than keep only the first");
}

#[test]
fn a_snapshot_lists_elements_by_number_and_find_keeps_those_whose_role_or_name_holds_each_word() {
    let mut search = element(2, "textbox", "Search");
    search.value = Some("cables".to_string());
    let mut agree = element(3, "checkbox", "Agree to the terms");
    agree.states = vec!["checked".to_string(), "required".to_string()];
    let mut card = element(4, "textbox", "Card number");
    card.in_frame = true;
    let listed = [element(1, "button", "Add to cart"), search, agree, card];
    let page = showing("https://shop.example/");

    let all = elements(&page, &listed, None, &mut deed()).text;
    let found = elements(&page, &listed, Some("CART button"), &mut deed()).text;
    let none = elements(&page, &listed, Some("checkout"), &mut deed()).text;
    let empty = elements(&page, &[], None, &mut deed()).text;

    assert_eq!(
        all,
        "The elements of \"Cables\" at https://shop.example/ a person can act on, by number, in the page's order. A \
         number stays its element's until the page changes.\n\n[1] button \"Add to cart\"\n[2] textbox \"Search\" \
         value=\"cables\"\n[3] checkbox \"Agree to the terms\" checked required\n[4] textbox \"Card number\" (in a frame \
         from another site)"
    );
    assert!(found.ends_with("\n[1] button \"Add to cart\""), "{found}");
    assert_eq!(none, "No element of \"Cables\" at https://shop.example/'s 4 has \"checkout\" in its role or name.");
    assert_eq!(empty, "\"Cables\" at https://shop.example/ has nothing a person can act on.");
}

#[test]
fn a_snapshot_over_the_limit_lists_the_first_elements_and_says_how_many_more() {
    let listed: Vec<Element> = (1..=2000).map(|number| element(number, "link", "A product with a long name")).collect();

    let said = elements(&showing("https://shop.example/"), &listed, None, &mut deed()).text;

    let shown = said.matches("\n[").count() - 1;
    assert!(said.len() <= ELEMENTS_CHARS + 200, "{}", said.len());
    assert!(said.ends_with(&format!("[Left out: {} more elements. `snapshot` with `find` lists only those whose role or name holds the words it's given.]", 2000 - shown)), "{}", &said[said.len() - 200..]);
}

#[test]
fn what_a_function_returned_is_said_as_json_cut_to_the_limit_or_what_it_threw() {
    // One key, since the order `serde_json` writes an object's keys in depends on what else is built with it.
    let value = evaluated(&Evaluated::Value(json!({ "titles": ["Cables", "Chargers"] })));
    let long = evaluated(&Evaluated::Value(json!("x ".repeat(EVALUATED_CHARS))));
    let threw = evaluated(&Evaluated::Threw("TypeError: x is not a function".to_string()));

    assert_eq!(value.text, "The function returned:\n\n{\"titles\":[\"Cables\",\"Chargers\"]}");
    assert!(long.text.contains("[Left out: the last "), "{}", &long.text[long.text.len() - 200..]);
    assert!(long.text.len() < EVALUATED_CHARS + 200);
    assert_eq!(evaluated(&Evaluated::Undefined).text, "The function returned undefined.");
    assert_eq!((threw.failed, threw.text.as_str()), (true, "The function threw TypeError: x is not a function"));
    assert!(evaluated(&Evaluated::DialogOpen).failed);
}

#[test]
fn a_page_changed_in_place_and_how_far_a_scroll_went_are_said_before_what_the_page_did() {
    let changed = Acted { load: Load::Changed, text: None, ..loaded("") };
    let at = |moved, page| Scrolled { page, moved, at: 875, shown: 1000, of: 5016 };

    let same = Acted { load: Load::SamePage, ..changed.clone() };
    let down = scrolled(Direction::Down, &at(875, true), &changed, &mut deed());
    let pane = scrolled(Direction::Up, &at(875, false), &same, &mut deed());
    let at_the_end = scrolled(Direction::Down, &at(0, true), &same, &mut deed());

    assert_eq!(
        down.text,
        "The page scrolled down by 875 pixels, and shows 875 to 1875 of its 5016. \"Cables\" at \
         https://shop.example/search?q=cables changed in place, and no new page loaded. `snapshot` lists what it shows \
         now. A number it gave before acts on its element only if the page kept that element."
    );
    assert!(pane.text.starts_with("The part of the page in the middle of the window scrolled up"), "{}", pane.text);
    assert!(at_the_end.text.starts_with("The page was already at its bottom, so it didn't move."));
}

#[test]
fn a_form_is_said_to_be_filled_field_by_field_and_fails_only_if_no_field_was() {
    let same = Acted { load: Load::SamePage, text: None, ..loaded("") };
    let (one, two) = (ElementNumber(1), ElementNumber(2));
    let fields = vec![(one, Ok(())), (two, Err(NotActed::Covered("div \"We use cookies\"".to_string())))];

    let partly = filled(3, &Filled { fields, acted: same.clone() }, &mut deed());
    let none = filled(1, &Filled { fields: vec![(one, Err(NotActed::Disabled))], acted: same.clone() }, &mut deed());
    let both = vec![(one, Err(NotActed::Disabled)), (two, Err(NotActed::Disabled))];
    let none_of_two = filled(2, &Filled { fields: both, acted: same.clone() }, &mut deed());
    let the_one = filled(1, &Filled { fields: vec![(one, Ok(()))], acted: same }, &mut deed());

    assert!(!partly.failed);
    assert!(
        partly.text.starts_with(
            "Filled 1 of the 3 fields. Element 2 is under div \"We use cookies\", which a click would reach instead"
        ),
        "{}",
        partly.text
    );
    assert!(partly.text.contains("A dialog opened, so the last field wasn't tried. The tab still shows"));
    assert!(none.failed);
    assert!(none.text.starts_with("Didn't fill the field. Element 1 is disabled"), "{}", none.text);
    assert!(none_of_two.text.starts_with("Filled none of the 2 fields. Element 1"), "{}", none_of_two.text);
    assert!(the_one.text.starts_with("Filled the field. The tab still shows"), "{}", the_one.text);
}

/// A page that draws its next results itself goes to their address without loading a document, which is a new page to
/// an agent, so its text comes as a new page's does.
#[test]
fn a_page_that_went_to_an_address_in_place_is_said_with_its_text() {
    let moved = acted(&Acted { load: Load::NewAddress, ..loaded("Cables, page 2") }, &deed());

    assert!(
        moved.text.starts_with(
            "The page went to \"Cables\" at https://shop.example/search?q=cables without loading a new document, and \
             put in what it shows. `snapshot` lists what it shows now. A number it gave before acts on its element \
             only if the page kept that element.\n\nThe page's text"
        ),
        "{}",
        moved.text
    );
    assert!(moved.text.ends_with("\n\nCables, page 2"), "{}", moved.text);
}

#[test]
fn a_number_from_before_the_page_changed_is_said_to_need_a_new_snapshot() {
    assert_eq!(
        not_acted(ElementNumber(12), &NotActed::Unnumbered(Unnumbered::PageChanged)),
        "Element 12 was numbered on a page the tab has since left or reloaded. `snapshot` numbers this page's \
         elements."
    );
}
