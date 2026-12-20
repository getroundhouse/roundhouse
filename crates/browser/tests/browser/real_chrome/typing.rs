//! Typing, pressing keys, filling a form and scrolling in real Chrome.

use browser::{
    ActError, Acted, CommandError, DialogKind, Direction, Key, Load, Named, NotActed, Scrolled, Tab, TextField,
};
use fetching::serving::{Reply, serve};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::acting::{LOADS, PATIENT, STAYS, by, not_acted, numbers};
use super::chrome::{Chrome, run, show};

/// The value of the element `name` names, in whichever frame it's in.
async fn value_of(tab: &Tab, name: &str) -> Value {
    let found = tab.element(numbers(tab).await[name], by(PATIENT)).await.unwrap();
    tab.call_on(&found, "function() { return this.value ?? this.innerText }", by(PATIENT)).await.unwrap()
}

const FORM: &str = r#"<!doctype html><title>Form</title>
<form action="/search"><input aria-label="Search" name="q" value="old words"><button>Go</button></form>
<textarea aria-label="Notes">old notes</textarea><div contenteditable role="textbox" aria-label="Editor">old text</div>
<input aria-label="Fixed" readonly value="fixed"><button>Not a field</button>
<input type="password" aria-label="Password"><div role="searchbox" aria-label="Pin" style="display: inline-block"><input type="password"></div>
<iframe src="FRAME" style="width: 300px; height: 60px"></iframe>"#;

/// From `localhost`, another site than the page's, as a payment form is.
const CARD: &str = r#"<!doctype html><input aria-label="Card number" value="0000">"#;

#[tokio::test(flavor = "multi_thread")]
async fn typing_replaces_what_a_field_holds_in_the_page_or_a_frame_and_submit_presses_enter() {
    let frame = serve(vec![("card".to_string(), vec![Reply::page(CARD)])]).unwrap();
    let frame_url = frame.base.replace("127.0.0.1", "localhost") + "/card";
    let site = serve(vec![
        ("form".to_string(), vec![Reply::page(FORM.replace("FRAME", &frame_url))]),
        ("search".to_string(), vec![Reply::page("<!doctype html><title>Results</title><p>Cables")]),
    ])
    .unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/form", site.base)).await;
    let numbered = numbers(&tab).await;
    let named = tab.named(numbered["Password"]);

    let mut into = Vec::new();
    for (name, text) in [("Notes", "new notes"), ("Editor", "new text"), ("Card number", "4242"), ("Notes", "")] {
        into.push(tab.type_text(numbered[name], text, false, STAYS, by(PATIENT)).await.unwrap().into);
    }
    let mut secret = Vec::new();
    for name in ["Password", "Pin"] {
        secret.push(tab.type_text(numbered[name], "hunter2", false, STAYS, by(PATIENT)).await.unwrap().into);
    }
    let typed = [value_of(&tab, "Notes").await, value_of(&tab, "Editor").await, value_of(&tab, "Card number").await];
    let listed = tab.elements(by(PATIENT)).await.unwrap().unwrap();
    let values: Vec<_> = listed.iter().filter_map(|element| element.value.as_deref()).collect();
    let refused = [
        not_acted(tab.type_text(numbered["Fixed"], "x", false, STAYS, by(PATIENT)).await),
        not_acted(tab.type_text(numbered["Not a field"], "x", false, STAYS, by(PATIENT)).await),
    ];
    let searched = tab.type_text(numbered["Search"], "usb c cable", true, LOADS, by(PATIENT)).await.unwrap();
    chrome.stop().await;

    assert_eq!(typed, [json!(""), json!("new text"), json!("4242")]);
    assert_eq!(named, Some(Named { role: "textbox".into(), name: "Password".into() }), "as snapshot listed it");
    assert_eq!(into, [TextField::Text; 4]);
    assert_eq!(secret, [TextField::Password; 2], "a password's field, or what holds one, is told from the rest");
    assert_eq!(
        values,
        ["old words", "new text", "fixed", "•••••••", "•••••••", "4242"],
        "a password is listed as dots"
    );
    assert_eq!(refused, [NotActed::TakesNoText, NotActed::TakesNoText]);
    assert_eq!((searched.acted.load, searched.acted.text.as_deref()), (Load::NewPage, Some("Cables")));
    let asked = site.requests().into_iter().filter(|request| request.starts_with("GET /search?"));
    let asked: Vec<_> = asked.map(|request| request.lines().next().unwrap_or_default().to_string()).collect();
    assert_eq!(asked, ["GET /search?q=usb+c+cable HTTP/1.1"], "what was in the field was replaced");
}

/// The page hears each key as a person's, with its modifiers, and Enter in a form's field sends the form.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_is_pressed_where_the_focus_is_with_its_modifiers() {
    let page = r#"<!doctype html><title>Keys</title><form action="/sent">
<input aria-label="First" name="first"><input aria-label="Second" name="second"><button>Send</button></form>
<script>window.heard = []; addEventListener('keydown', (e) => heard.push([e.key, e.code, e.ctrlKey, e.shiftKey]));</script>"#;
    let site = serve(vec![
        ("keys".to_string(), vec![Reply::page(page)]),
        ("sent".to_string(), vec![Reply::page("<!doctype html><title>Sent</title>")]),
    ])
    .unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/keys", site.base)).await;
    let numbered = numbers(&tab).await;
    let key = |name: &str| Key::parse(name).unwrap();

    tab.type_text(numbered["First"], "abc", false, STAYS, by(PATIENT)).await.unwrap();
    for name in ["Backspace", "Tab", "Shift+x", "Control+k"] {
        tab.press(&key(name), STAYS, by(PATIENT)).await.unwrap();
    }
    let heard = run(&tab, "JSON.stringify(heard)").await.unwrap();
    let sent = tab.press(&key("Enter"), LOADS, by(PATIENT)).await.unwrap();
    chrome.stop().await;

    let heard: Value = serde_json::from_str(heard.as_str().unwrap()).unwrap();
    assert_eq!(
        heard,
        json!([
            ["Backspace", "Backspace", false, false],
            ["Tab", "Tab", false, false],
            ["X", "KeyX", false, true],
            ["k", "KeyK", true, false],
        ])
    );
    assert_eq!((sent.load, sent.showing.address), (Load::NewPage, format!("{}/sent?first=ab&second=X", site.base)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_form_is_filled_field_by_field_saying_which_couldnt_be() {
    let page = r#"<!doctype html><title>Fill</title><input aria-label="Name" value="old">
<input type="checkbox" aria-label="Agree"><input type="checkbox" aria-label="News" checked>
<input type="radio" name="size" aria-label="Small" checked><input type="radio" name="size" aria-label="Large">
<select aria-label="Country"><option>Canada</option><option value="fr">France</option></select>
<button>Not a field</button>
<script>window.chosen = []; document.querySelector('select').addEventListener('change', (e) => chosen.push(e.target.value));</script>"#;
    let site = serve(vec![("fill".to_string(), vec![Reply::page(page)])]).unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/fill", site.base)).await;
    let numbered = numbers(&tab).await;
    let fields = [
        ("Name", "Ada"),
        ("Agree", "true"),
        ("News", "false"),
        ("Small", "false"),
        ("Large", "true"),
        ("Country", "France"),
        ("Country", "Spain"),
        ("Agree", "yes"),
        ("Not a field", "x"),
    ]
    .map(|(name, value)| (numbered[name], value.to_string()));

    let filled = tab.fill(&fields, STAYS, by(PATIENT)).await.unwrap();
    let values = run(
        &tab,
        "JSON.stringify([...document.querySelectorAll('input, select')].map((field) => \
         field.type === 'checkbox' || field.type === 'radio' ? field.checked : field.value).concat([chosen]))",
    )
    .await
    .unwrap();
    chrome.stop().await;

    let outcomes: Vec<_> = filled.fields.iter().map(|(_, outcome)| outcome.clone()).collect();
    assert_eq!(
        outcomes,
        [
            Ok(()),
            Ok(()),
            Ok(()),
            Err(NotActed::RadioCleared),
            Ok(()),
            Ok(()),
            Err(NotActed::NoOption),
            Err(NotActed::NotTrueOrFalse),
            Err(NotActed::TakesNoText),
        ]
    );
    assert_eq!(filled.fields.iter().map(|(number, _)| *number).collect::<Vec<_>>(), fields.map(|(number, _)| number));
    let values: Value = serde_json::from_str(values.as_str().unwrap()).unwrap();
    assert_eq!(values, json!(["Ada", true, false, false, true, "fr", ["fr"]]));
}

/// A list whose page asks before it takes a choice holds the page as the choice is made, so filling says the dialog
/// opened as soon as it does, with the list filled and the field after it untried. A field whose page asks as it's
/// clicked takes no text.
#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_a_choice_or_a_click_on_a_field_opens_is_said_as_soon_as_it_opens() {
    let page = r#"<!doctype html><title>Asks</title><input aria-label="Name" onclick="alert('Name yourself?')">
<select aria-label="Plan" onchange="confirm('Change your plan?')"><option>Free</option><option>Paid</option></select>"#;
    let site = serve(vec![("asks".to_string(), vec![Reply::page(page)])]).unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/asks", site.base)).await;
    let numbered = numbers(&tab).await;
    let fields = [(numbered["Plan"], "Paid".to_string()), (numbered["Name"], "Ada".to_string())];

    let started = Instant::now();
    let filled = tab.fill(&fields, STAYS, by(PATIENT)).await.unwrap();
    let took = started.elapsed();
    tab.answer_dialog(true, None, STAYS, by(PATIENT)).await.unwrap();
    let typed = tab.type_text(numbered["Name"], "Ada", false, STAYS, by(PATIENT)).await;
    chrome.stop().await;

    assert!(matches!(typed, Err(ActError::Command(CommandError::DialogOpen))), "{typed:?}");
    assert_eq!(filled.fields, [(numbered["Plan"], Ok(()))]);
    let dialog = filled.acted.dialog.unwrap();
    assert_eq!((dialog.kind, dialog.message.as_str()), (DialogKind::Confirm, "Change your plan?"));
    assert!(took < PATIENT / 2, "it took {took:?}");
}

async fn scroll(tab: &Tab, direction: Direction) -> (Scrolled, Acted) {
    tab.scroll(direction, STAYS, by(PATIENT)).await.unwrap().unwrap()
}

/// A part of the page in the middle of the window that scrolls apart from it is what scrolls, as a person's wheel
/// there would.
#[tokio::test(flavor = "multi_thread")]
async fn scrolling_moves_most_of_a_window_and_says_how_far_through_it_is() {
    let site = serve(vec![
        (
            "long".to_string(),
            vec![Reply::page(r#"<!doctype html><title>Long</title><div style="height: 5000px"></div>"#)],
        ),
        (
            "pane".to_string(),
            vec![Reply::page(
                r#"<!doctype html><title>Pane</title><div style="position: fixed; inset: 0; overflow: auto">
<div style="height: 3000px"></div></div>"#,
            )],
        ),
    ])
    .unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/long", site.base)).await;

    let (down, acted) = scroll(&tab, Direction::Down).await;
    let (up, _) = scroll(&tab, Direction::Up).await;
    let (at_the_top, _) = scroll(&tab, Direction::Up).await;
    let (sideways, _) = scroll(&tab, Direction::Right).await;
    show(&tab, &format!("{}/pane", site.base)).await;
    let (pane, _) = scroll(&tab, Direction::Down).await;
    chrome.stop().await;

    assert!(down.page && down.moved == down.at && down.at > down.shown / 2, "{down:?}");
    assert_eq!(down.moved, (down.shown * 7 + 4) / 8, "seven eighths of the window, rounded: {down:?}");
    assert_eq!(down.of, 5016, "the page's height, with the body's margins");
    assert_eq!(acted.load, Load::SamePage);
    assert_eq!((up.moved, up.at), (down.moved, 0));
    assert_eq!((at_the_top.moved, at_the_top.at), (0, 0));
    assert_eq!(sideways.moved, 0, "nothing is wider than the window");
    assert!(!pane.page && pane.moved > 0 && pane.of == 3000, "{pane:?}");
}
