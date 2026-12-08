use std::time::Duration;

use browser::{Element, ElementError, ElementNumber, Evaluated, Tab, Unnumbered};
use fetching::serving::{Reply, serve};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::chrome::{Chrome, show};

const PATIENT: Duration = Duration::from_secs(8);

fn by(after: Duration) -> Instant {
    Instant::now() + after
}

/// A frame from `localhost`, another site than the page's `127.0.0.1`, as a payment form is.
const PAGE: &str = r#"<!doctype html><title>Form</title>
<button id="kept">Keep</button><input id="search" aria-label="Search" value="cables">
<label><input id="agree" type="checkbox" checked> Agree</label><a id="next" href="/next">Next</a>
<div id="changing"></div><button id="goes">Goes</button><p>Words that aren't acted on</p>
<iframe src="FRAME" style="width: 400px; height: 200px"></iframe>
<div style="height: 3000px"></div><button id="far">Far down</button>"#;

const FRAME: &str = r#"<!doctype html><input id="card" aria-label="Card number"><button>Pay</button>"#;

fn named<'a>(elements: &'a [Element], name: &str) -> &'a Element {
    elements.iter().find(|element| element.name == name).unwrap_or_else(|| panic!("no {name} in {elements:#?}"))
}

/// The element's `id`, as the page has it, which says the number found the element it was given.
async fn id_of(tab: &Tab, number: ElementNumber) -> Result<Value, String> {
    let found = tab.element(number, by(PATIENT)).await.map_err(|e| format!("{e:?}"))?;
    tab.call_on(&found, "function() { return this.id }", by(PATIENT)).await.map_err(|e| e.to_string())
}

async fn run(tab: &Tab, function: &str) {
    let ran = tab.evaluate(function, by(PATIENT)).await.unwrap();
    assert!(!matches!(ran, Evaluated::Threw(_) | Evaluated::DialogOpen), "{ran:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn snapshots_number_what_can_be_acted_on_frames_from_another_site_included_and_keep_each_number_on_its_page() {
    let frame = serve(vec![("frame".to_string(), vec![Reply::page(FRAME)])]).unwrap();
    let frame_url = frame.base.replace("127.0.0.1", "localhost") + "/frame";
    let site = serve(vec![
        ("form".to_string(), vec![Reply::page(PAGE.replace("FRAME", &frame_url))]),
        ("next".to_string(), vec![Reply::page("<!doctype html><title>Next</title><button>Back</button>")]),
    ])
    .unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/form", site.base)).await;

    let first = tab.elements(by(PATIENT)).await.unwrap().unwrap();
    let (kept, goes, card) = (named(&first, "Keep").number, named(&first, "Goes").number, named(&first, "Card number"));
    run(&tab, "() => scrollTo(0, 2000)").await;
    run(&tab, "() => { document.getElementById('changing').innerHTML = '<button>New</button>' }").await;
    let after_changes = [id_of(&tab, kept).await, id_of(&tab, card.number).await];
    let second = tab.elements(by(PATIENT)).await.unwrap().unwrap();
    let card_found = tab.element(card.number, by(PATIENT)).await.unwrap();
    let card_middle = tab.point_at(&card_found, by(PATIENT)).await.unwrap();
    let frame_box = tab.evaluate("() => { const at = document.querySelector('iframe').getBoundingClientRect(); return [at.left, at.top, at.right, at.bottom] }", by(PATIENT)).await.unwrap();
    run(&tab, "() => document.getElementById('goes').remove()").await;
    let removed = tab.element(goes, by(PATIENT)).await;
    let never = tab.element(ElementNumber(999), by(PATIENT)).await;
    show(&tab, &format!("{}/next", site.base)).await;
    let left = tab.element(kept, by(PATIENT)).await;
    let on_next = tab.elements(by(PATIENT)).await.unwrap().unwrap();
    chrome.stop().await;

    let listed: Vec<_> = first.iter().map(|element| (element.role.as_str(), element.name.as_str())).collect();
    assert_eq!(
        listed,
        [
            ("button", "Keep"),
            ("textbox", "Search"),
            ("checkbox", "Agree"),
            ("link", "Next"),
            ("button", "Goes"),
            ("textbox", "Card number"),
            ("button", "Pay"),
            ("button", "Far down"),
        ]
    );
    let numbers: Vec<_> = first.iter().map(|element| element.number.0).collect();
    assert_eq!(numbers, (1..=8).collect::<Vec<_>>());
    assert_eq!(named(&first, "Search").value.as_deref(), Some("cables"));
    assert_eq!(named(&first, "Agree").states, ["checked"]);
    assert_eq!((card.in_frame, named(&first, "Keep").in_frame), (true, false));
    assert_eq!(after_changes, [Ok(json!("kept")), Ok(json!("card"))], "after scrolling and a change elsewhere");
    let renumbered: Vec<_> = second.iter().map(|element| (element.name.as_str(), element.number.0)).collect();
    assert_eq!(renumbered[..6], [("Keep", 1), ("Search", 2), ("Agree", 3), ("Next", 4), ("New", 9), ("Goes", 5)]);
    let Evaluated::Value(frame_box) = frame_box else { panic!("{frame_box:?}") };
    let [left_edge, top, right, bottom] = serde_json::from_value::<[f64; 4]>(frame_box).unwrap();
    assert!((left_edge..right).contains(&card_middle.0) && (top..bottom).contains(&card_middle.1), "{card_middle:?}");
    assert!(matches!(removed, Err(ElementError::Gone)), "{removed:?}");
    assert!(matches!(never, Err(ElementError::Unnumbered(Unnumbered::NeverGiven))), "{never:?}");
    assert!(matches!(left, Err(ElementError::Unnumbered(Unnumbered::PageChanged))), "{left:?}");
    assert_eq!((on_next[0].name.as_str(), on_next[0].number), ("Back", ElementNumber(1)), "a new page numbers from 1");
}

/// A script that throws says what, one that never ends is stopped by its time, and the page answers after.
#[tokio::test(flavor = "multi_thread")]
async fn a_script_run_in_the_page_returns_its_value_or_what_it_threw_and_is_stopped_at_its_time() {
    let site =
        serve(vec![("page".to_string(), vec![Reply::page("<!doctype html><title>Scripted</title><p>Hi")])]).unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/page", site.base)).await;

    let value = tab.evaluate("() => ({ title: document.title, links: [1, 2] })", by(PATIENT)).await.unwrap();
    let awaited =
        tab.evaluate("async () => new Promise((done) => setTimeout(() => done('later'), 50))", by(PATIENT)).await;
    let expression = tab.evaluate("document.title", by(PATIENT)).await.unwrap();
    let nothing = tab.evaluate("() => { document.title = 'Changed' }", by(PATIENT)).await.unwrap();
    let threw = tab.evaluate("() => null.property", by(PATIENT)).await.unwrap();
    let started = Instant::now();
    let endless = tab.evaluate("() => { while (true) {} }", by(Duration::from_secs(1))).await;
    let took = started.elapsed();
    let after = tab.evaluate("() => document.title", by(PATIENT)).await.unwrap();
    chrome.stop().await;

    assert_eq!(value, Evaluated::Value(json!({ "title": "Scripted", "links": [1, 2] })));
    assert_eq!(awaited.unwrap(), Evaluated::Value(json!("later")));
    assert_eq!(expression, Evaluated::Value(json!("Scripted")), "source that isn't a function comes to its value");
    assert_eq!(nothing, Evaluated::Undefined);
    let Evaluated::Threw(thrown) = threw else { panic!("{threw:?}") };
    assert!(thrown.starts_with("TypeError: Cannot read properties of null"), "{thrown}");
    assert!(endless.is_err(), "{endless:?}");
    assert!(took < Duration::from_secs(3), "it took {took:?}");
    assert_eq!(after, Evaluated::Value(json!("Changed")));
}
