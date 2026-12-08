//! What each tool's call is summed up as, for a chat's line: what it did, by the element's name and the page's site,
//! that it changed nothing, or that it couldn't. *Unconfirmed:* the words.

use browser::{Acted, Direction, Element, ElementNumber, Evaluated, Filled, Key, Load, Named, NotActed, Scrolled};
use browser::{Openable, Showing, TextField};
use protocol::worker::{BrowserAnswer, BrowserTabId};

use super::super::calls::BrowserCall;
use super::super::summaries::Deed;
use super::super::words::{acted, answered, elements, evaluated, filled, scrolled, summed};

const PAGE: &str = "https://www.shop.example/search?q=cables";

fn named(number: ElementNumber) -> Option<Named> {
    let (role, name) = match number.0 {
        1 => ("button", "Next page"),
        2 => ("searchbox", "Search"),
        3 => ("textbox", "Password"),
        4 => ("textbox", "Email"),
        5 => ("link", "  "),
        6 => ("img", ""),
        7 => ("link", "A cable of braided nylon, two metres long, that charges a laptop at 100 W and moves data"),
        8 => ("button", "\u{202E}Pay\u{200B} now"),
        9 => ("link", "\u{200B}"),
        _ => return None,
    };
    Some(Named { role: role.to_string(), name: name.to_string() })
}

fn deed(call: &BrowserCall) -> Deed {
    Deed::of(call, named)
}

fn number(number: u32) -> ElementNumber {
    ElementNumber(number)
}

fn after(load: Load) -> Acted {
    Acted {
        showing: Showing { title: "Cables".to_string(), address: PAGE.to_string() },
        load,
        dialog: None,
        challenge: None,
        refused: None,
        text: None,
        opened: Vec::new(),
    }
}

fn summary(answer: &BrowserAnswer) -> &str {
    answer.summary.as_deref().unwrap_or("(none)")
}

/// Each tool once, as the hub sums up a call that did what it's for.
#[test]
fn a_call_that_worked_says_what_it_did_to_what_and_on_which_site() {
    let loaded = after(Load::NewPage);
    let acting = |call: BrowserCall| acted(&loaded, &deed(&call)).summary.unwrap_or_default();
    let typing = |text: &str, submit: bool, element: u32, into: TextField| {
        let mut deed = deed(&BrowserCall::Type { element: number(element), text: text.to_string(), submit });
        deed.typed_into(into);
        acted(&loaded, &deed).summary.unwrap_or_default()
    };
    let showing = Showing { title: "Cables".to_string(), address: PAGE.to_string() };
    let listed = [Element { number: number(1), role: "button".into(), name: "Add to cart".into(), ..element() }];
    let mut snapshot = deed(&BrowserCall::Snapshot { find: None });
    let mut finding = deed(&BrowserCall::Snapshot { find: Some("add to cart".to_string()) });
    let ran = summed(evaluated(&Evaluated::Undefined), &deed(&BrowserCall::Evaluate { function: "f".into() }), PAGE);
    let fields = vec![(number(4), "ada@example.com".to_string()), (number(3), "hunter2".to_string())];
    let mut filling = deed(&BrowserCall::FillForm { fields });
    let all_filled = Filled { fields: vec![(number(4), Ok(())), (number(3), Ok(()))], acted: loaded.clone() };
    let mut scrolling = deed(&BrowserCall::Scroll { direction: Direction::Down });
    let moved = Scrolled { page: true, moved: 800, at: 800, shown: 900, of: 5000 };
    let switched = deed(&BrowserCall::Tabs { switch: Some(BrowserTabId::new("T2")) });

    let said = [
        acting(BrowserCall::Navigate { to: Openable::parse("https://www.shop.example/").unwrap() }),
        acting(BrowserCall::NavigateBack),
        summary(&elements(&showing, &listed, None, &mut snapshot)).to_string(),
        summary(&elements(&showing, &listed, Some("add to cart"), &mut finding)).to_string(),
        summary(&ran).to_string(),
        deed(&BrowserCall::TakeScreenshot).done(PAGE),
        deed(&BrowserCall::Tabs { switch: None }).done(""),
        switched.done(PAGE),
        acting(BrowserCall::Click { element: number(1) }),
        typing("usb c cable", true, 2, TextField::Text),
        acting(BrowserCall::PressKey { key: Key::parse("Enter").unwrap(), given: "Enter".to_string() }),
        summary(&filled(2, &all_filled, &mut filling)).to_string(),
        summary(&scrolled(Direction::Down, &moved, &loaded, &mut scrolling)).to_string(),
        summary(&answered(true, &loaded, &deed(&BrowserCall::HandleDialog { accept: true, prompt_text: None })))
            .to_string(),
        summary(&answered(false, &loaded, &deed(&BrowserCall::HandleDialog { accept: false, prompt_text: None })))
            .to_string(),
    ];

    assert_eq!(
        said,
        [
            "Opened shop.example",
            "Went back to shop.example",
            "Listed 1 element on shop.example",
            "Found 1 element matching \"add to cart\" on shop.example",
            "Ran JavaScript on shop.example",
            "Took a screenshot of shop.example",
            "Listed the tabs",
            "Switched to a tab on shop.example",
            "Clicked Next page on shop.example",
            "Typed usb c cable into Search and pressed Enter on shop.example",
            "Pressed Enter on shop.example",
            "Filled Email and Password on shop.example",
            "Scrolled down on shop.example",
            "Accepted the dialog on shop.example",
            "Dismissed the dialog on shop.example",
        ]
    );
}

/// What was typed is the agent's input, which the call's own record holds, but a summary never repeats a password.
#[test]
fn what_was_typed_into_a_passwords_field_is_left_out_and_the_field_is_said_by_its_name() {
    let loaded = after(Load::SamePage);
    let typed = |into: TextField| {
        let mut deed = deed(&BrowserCall::Type { element: number(3), text: "hunter2".to_string(), submit: false });
        deed.typed_into(into);
        acted(&loaded, &deed).summary.unwrap_or_default()
    };
    let refused = deed(&BrowserCall::Type { element: number(3), text: "hunter2".to_string(), submit: true }).couldnt();

    let said = [typed(TextField::Password), typed(TextField::Text), refused];

    assert_eq!(
        said,
        [
            "Typed into Password on shop.example",
            "Typed hunter2 into Password on shop.example",
            "Couldn't type into Password"
        ]
    );
    assert!(!said[0].contains("hunter2") && !said[2].contains("hunter2"));
}

/// Changing nothing isn't failing, so it's said as what was done, and how it came to nothing where the hub knows.
#[test]
fn a_call_that_changed_nothing_says_so_where_the_hub_can_tell() {
    let same = after(Load::SamePage);
    let showing = Showing { title: "Cables".to_string(), address: PAGE.to_string() };
    let mut scrolling = deed(&BrowserCall::Scroll { direction: Direction::Down });
    let at_the_end = Scrolled { page: true, moved: 0, at: 4100, shown: 900, of: 5000 };
    let mut finding = deed(&BrowserCall::Snapshot { find: Some("checkout".to_string()) });
    let fields = vec![(number(4), "a".to_string()), (number(3), "b".to_string())];
    let mut filling = deed(&BrowserCall::FillForm { fields });
    let partly =
        Filled { fields: vec![(number(4), Ok(())), (number(3), Err(NotActed::Disabled))], acted: same.clone() };

    let said = [
        acted(&same, &deed(&BrowserCall::Click { element: number(1) })).summary,
        scrolled(Direction::Down, &at_the_end, &same, &mut scrolling).summary,
        elements(&showing, &[], Some("checkout"), &mut finding).summary,
        filled(2, &partly, &mut filling).summary,
    ];

    assert_eq!(
        said.map(Option::unwrap_or_default),
        [
            "Clicked Next page on shop.example",
            "Scrolled down on shop.example, already at the bottom",
            "Found nothing matching \"checkout\" on shop.example",
            "Filled 1 of 2 fields on shop.example",
        ]
    );
}

/// Why is said in the result's text, so the summary says only what couldn't be done.
#[test]
fn a_call_that_failed_says_what_it_couldnt_do() {
    let couldnt = |call: BrowserCall| deed(&call).couldnt();
    let not_loaded = after(Load::Failed("net::ERR_NAME_NOT_RESOLVED".to_string()));
    let fields = vec![(number(4), "a".to_string()), (number(3), "b".to_string())];
    let none_filled = Filled { fields: vec![(number(4), Err(NotActed::Disabled))], acted: after(Load::SamePage) };

    let said = [
        couldnt(BrowserCall::Navigate { to: Openable::parse("https://www.shop.example/").unwrap() }),
        Deed::opening("file:///etc/hosts").couldnt(),
        couldnt(BrowserCall::NavigateBack),
        couldnt(BrowserCall::Snapshot { find: None }),
        couldnt(BrowserCall::Snapshot { find: Some("add to cart".to_string()) }),
        couldnt(BrowserCall::Evaluate { function: "f".into() }),
        couldnt(BrowserCall::TakeScreenshot),
        couldnt(BrowserCall::Tabs { switch: None }),
        couldnt(BrowserCall::Tabs { switch: Some(BrowserTabId::new("T2")) }),
        couldnt(BrowserCall::Click { element: number(1) }),
        couldnt(BrowserCall::Type { element: number(2), text: "usb c cable".to_string(), submit: false }),
        summary(&filled(1, &none_filled, &mut deed(&BrowserCall::FillForm { fields }))).to_string(),
        Deed::pressing("Hyper+q").couldnt(),
        couldnt(BrowserCall::Scroll { direction: Direction::Up }),
        couldnt(BrowserCall::HandleDialog { accept: true, prompt_text: None }),
        summary(&acted(&not_loaded, &deed(&BrowserCall::NavigateBack))).to_string(),
        summary(&acted(&not_loaded, &deed(&BrowserCall::Click { element: number(1) }))).to_string(),
    ];

    assert_eq!(
        said,
        [
            "Couldn't open shop.example",
            "Couldn't open the address",
            "Couldn't go back",
            "Couldn't list what can be acted on",
            "Couldn't look for \"add to cart\"",
            "Couldn't run JavaScript",
            "Couldn't take a screenshot",
            "Couldn't list the tabs",
            "Couldn't switch tabs",
            "Couldn't click Next page",
            "Couldn't type into Search",
            "Couldn't fill Email and Password",
            "Couldn't press Hyper+q",
            "Couldn't scroll up",
            "Couldn't accept the dialog",
            "Couldn't go back",
            "Clicked Next page, and the page didn't load",
        ]
    );
}

/// A number means nothing to a person, so an element is said by its name, or else its role, and a long name is cut so
/// the line has room for the site. A page names its elements, so what would hide or reorder a line's text is left out.
#[test]
fn an_element_is_said_by_its_name_or_its_role_and_never_its_number() {
    let click = |element: u32| deed(&BrowserCall::Click { element: number(element) }).done(PAGE);
    let fields = (1..=4).map(|field| (number(field), String::new())).collect();

    let said = [
        click(5),
        click(6),
        click(99),
        click(7),
        click(8),
        click(9),
        deed(&BrowserCall::FillForm { fields }).done(PAGE),
    ];

    assert_eq!(
        said,
        [
            "Clicked a link on shop.example",
            "Clicked an img on shop.example",
            "Clicked an element on shop.example",
            "Clicked A cable of braided nylon, two metres long, that charges a… on shop.example",
            "Clicked Pay now on shop.example",
            "Clicked a link on shop.example",
            "Filled 4 fields on shop.example",
        ]
    );
    assert!(said.iter().all(|said| !said.contains("99")));
}

fn element() -> Element {
    Element {
        number: ElementNumber(0),
        role: String::new(),
        name: String::new(),
        value: None,
        states: Vec::new(),
        in_frame: false,
    }
}
