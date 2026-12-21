//! Clicking and answering a dialog in real Chrome, and what each says it did.

use std::collections::HashMap;
use std::time::Duration;

use browser::{ActError, AfterAction, CommandError, DialogKind, ElementNumber, Load, NotActed, Tab, Unnumbered};
use fetching::serving::{Release, Reply, Server, serve};
use serde_json::json;
use tokio::time::Instant;

use super::chrome::{Chrome, READ, openable, run};

/// Far longer than any page here takes, so a test that waits it out fails as one that took too long.
pub(super) const PATIENT: Duration = Duration::from_secs(8);
/// Far longer than `waiting::LIMIT`, so a call that waits out `load_begins` or its caller deadline instead of returning
/// on the event fails `waiting::task::for_signal` without a wall-clock stopwatch.
pub(super) const NEVER_WAIT: Duration = Duration::from_mins(10);
/// For an action that loads a page, which is said as soon as the load begins.
pub(super) const LOADS: AfterAction = AfterAction { load_begins: PATIENT, reading: READ };
/// As [`LOADS`], with `load_begins` far longer than `waiting::LIMIT`, to prove an action ends on the page event.
pub(super) const LOADS_NEVER_WAIT: AfterAction = AfterAction { load_begins: NEVER_WAIT, reading: READ };
/// For an action that loads nothing, which waits all of it. What it changes in the page it changes as it's done.
pub(super) const STAYS: AfterAction = AfterAction { load_begins: Duration::from_millis(100), reading: READ };
/// For an action whose page does something a moment after it, as a script does once the dialog holding it is answered,
/// which begins well within this.
const SOON_AFTER: AfterAction = AfterAction { load_begins: Duration::from_millis(500), reading: READ };

pub(super) fn by(after: Duration) -> Instant {
    Instant::now() + after
}

/// Each element `snapshot` would list, by its name.
pub(super) async fn numbers(tab: &Tab) -> HashMap<String, ElementNumber> {
    let elements = tab.elements(by(PATIENT)).await.unwrap().unwrap();
    elements.into_iter().map(|element| (element.name, element.number)).collect()
}

/// Clicks with a 10-minute `load_begins` and deadline, wrapped in `waiting::task::for_signal`, so a click that waits
/// out `load_begins` instead of returning on the page event fails without a wall-clock stopwatch.
async fn click_at_once(tab: &Tab, number: ElementNumber, what: &str) -> browser::Acted {
    waiting::task::for_signal(what, tab.click(number, LOADS_NEVER_WAIT, by(NEVER_WAIT))).await.unwrap()
}

pub(super) fn not_acted<T: std::fmt::Debug>(done: Result<T, ActError>) -> NotActed {
    match done {
        Err(ActError::Not(not)) => not,
        other => panic!("acted: {other:?}"),
    }
}

const ACTS: &str = r##"<!doctype html><title>Acts</title>
<a href="/next">Next</a> <a href="#below">Below</a> <a href="/nocontent">No content</a>
<button onclick="document.body.append('Added')">Add</button> <button>Nothing</button>
<div id="below" style="margin-top: 2000px">The end</div>"##;
const NEXT: &str = "<!doctype html><title>Next</title><p>The next page";

/// A click on a link answered with 204, or on one to a part of the page, starts a load and stops it within
/// milliseconds, so it's said as soon as it stops, not once the wait for a load has passed.
#[tokio::test(flavor = "multi_thread")]
async fn a_click_says_whether_a_page_loaded_with_its_text_or_that_the_page_stayed_or_changed_in_place() {
    let site = serve(vec![
        ("acts".to_string(), vec![Reply::page(ACTS)]),
        ("next".to_string(), vec![Reply::page(NEXT)]),
        ("nocontent".to_string(), vec![Reply::page_with("204 No Content", "")]),
    ])
    .unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/acts", site.base)).await;
    let numbered = numbers(&tab).await;

    let nothing = tab.click(numbered["Nothing"], STAYS, by(PATIENT)).await.unwrap();
    let added = tab.click(numbered["Add"], STAYS, by(PATIENT)).await.unwrap();
    let clicks_heard = run(&tab, "document.body.textContent.split('Added').length - 1").await.unwrap();
    let no_content = click_at_once(&tab, numbered["No content"], "204 click waited out load_begins").await;
    let below = click_at_once(&tab, numbered["Below"], "fragment click waited out load_begins").await;
    let next = tab.click(numbered["Next"], LOADS, by(PATIENT)).await.unwrap();
    chrome.stop().await;

    assert_eq!((nothing.load, nothing.text, nothing.opened), (Load::SamePage, None, Vec::new()));
    assert_eq!((added.load, added.text, clicks_heard), (Load::Changed, None, json!(1)));
    assert_eq!(no_content.load, Load::SamePage);
    assert_eq!(
        (below.load, below.showing.address, below.text),
        (Load::Changed, format!("{}/acts#below", site.base), None)
    );
    assert_eq!(
        (next.load, next.showing.title.as_str(), next.text.as_deref()),
        (Load::NewPage, "Next", Some("The next page"))
    );
}

const RESULTS: &str = r#"<!doctype html><title>Results</title>
<button onclick="history.pushState({}, '', '/results/2'); show('/more')">Next page</button>
<div id="list">The first results</div>
<script>
const show = (from) => fetch(from).then((r) => r.text()).then((results) => { list.innerText = results });
addEventListener('popstate', () => show('/first'));
</script>"#;

/// Long after a page's load stops, and longer than a page that began no request is waited for.
const HELD: Duration = Duration::from_millis(750);

/// What `acting` comes to, with `path`, which `release` holds, answered [`HELD`] after the site is asked for it, so
/// only following the request waits for it.
pub(super) async fn answered_later<T>(
    site: &Server,
    path: &str,
    release: Release,
    acting: impl Future<Output = T>,
) -> T {
    let answering = async {
        let asked = || site.asked().iter().any(|asked| asked == path);
        waiting::task::wait(format!("{path} wasn't asked for"), asked).await;
        #[expect(clippy::disallowed_methods, reason = "a site that answers a while after it's asked")]
        tokio::time::sleep(HELD).await;
        release.now();
    };
    tokio::join!(acting, answering).0
}

fn results_site() -> (Server, Release, Release) {
    let (more, more_later) = Reply::page("The second results").held_after(0);
    let (first, first_later) = Reply::page("The first results again").held_after(0);
    let site = serve(vec![
        ("results".to_string(), vec![Reply::page(RESULTS)]),
        ("more".to_string(), vec![more]),
        ("first".to_string(), vec![first]),
    ])
    .unwrap();
    (site, more_later, first_later)
}

/// A page that draws its next results itself changes its address with the history API and fetches them, loading no
/// document, which Chrome says as a load that stops at once. The click waits for the fetch, and says the new address
/// with the results' text.
#[tokio::test(flavor = "multi_thread")]
async fn a_click_that_takes_a_page_to_another_address_in_place_says_what_it_put_in_once_it_has() {
    let (site, more_later, _first_later) = results_site();
    let chrome = Chrome::start().await;
    let results = format!("{}/results", site.base);
    let tab = chrome.tab_showing(&results).await;
    let numbered = numbers(&tab).await;

    let clicking = tab.click(numbered["Next page"], LOADS, by(PATIENT));
    let next = answered_later(&site, "more", more_later, clicking).await.unwrap();
    chrome.stop().await;

    assert_eq!(
        (next.load, next.showing.address, next.text.as_deref()),
        (Load::NewAddress, format!("{results}/2"), Some("Next page\nThe second results"))
    );
}

/// The page puts its first results back as it's gone back to, which going back waits for as a click does. Going to a
/// part of the page loads nothing, and changes only the address's fragment.
#[tokio::test(flavor = "multi_thread")]
async fn going_back_in_place_says_what_the_page_put_in_and_going_to_a_part_of_it_only_its_address() {
    let (site, _more_later, first_later) = results_site();
    let chrome = Chrome::start().await;
    let results = format!("{}/results", site.base);
    let tab = chrome.tab_showing(&results).await;
    run(&tab, "history.pushState({}, '', '/results/2')").await.unwrap();

    let previous = tab.previous(by(PATIENT)).await.unwrap().unwrap();
    let back = answered_later(&site, "first", first_later, tab.go_back_to(&previous, READ, by(PATIENT))).await.unwrap();
    let part = tab.navigate(&openable(&format!("{results}#part")), READ, by(PATIENT)).await.unwrap();
    chrome.stop().await;

    assert_eq!(
        (back.load, back.showing.address, back.text.as_deref()),
        (Load::NewAddress, results.clone(), Some("Next page\nThe first results again"))
    );
    assert_eq!((part.load, part.showing.address, part.text), (Load::Changed, format!("{results}#part"), None));
}

/// A tab a page opens goes in front of the chat's, where Chrome holds a mouse's moves, so an action brings the chat's
/// tab back in front first, as a person does to act on it. The wait after a click ends as the tab is listed, however
/// long it's given, and a tab a page opens after the answer is listed once it opens.
#[tokio::test(flavor = "multi_thread")]
async fn a_click_that_opens_a_tab_says_which_and_the_chats_tab_still_takes_a_click_after() {
    let page = r#"<!doctype html><title>Opens</title><a href="/next" target="_blank">New tab</a> <a href="/next">Next</a>
<button onclick="setTimeout(() => window.open('/next'), 500)">Later</button>"#;
    let site =
        serve(vec![("opens".to_string(), vec![Reply::page(page)]), ("next".to_string(), vec![Reply::page(NEXT)])])
            .unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/opens", site.base)).await;
    let numbered = numbers(&tab).await;
    let listed = || chrome.contexts.tabs(tab.context()).iter().map(|tab| tab.target().clone()).collect::<Vec<_>>();

    let opened = click_at_once(&tab, numbered["New tab"], "new-tab click waited out load_begins").await;
    let behind = run(&tab, "document.visibilityState").await.unwrap();
    let tabs = listed();
    tab.click(numbered["Later"], STAYS, by(PATIENT)).await.unwrap();
    let later = waiting::task::wait_ok_async(|| async {
        let now = listed();
        if now.len() == 3 { Ok(now) } else { Err(format!("{now:?}")) }
    })
    .await;
    let next = tab.click(numbered["Next"], LOADS, by(PATIENT)).await.unwrap();
    chrome.stop().await;

    assert_eq!(later[..2], tabs[..]);
    assert_eq!(opened.load, Load::SamePage);
    assert_eq!(opened.opened, tabs[1..], "the tab the page opened");
    assert_eq!(behind, json!("hidden"));
    assert_eq!((next.load, next.showing.title.as_str()), (Load::NewPage, "Next"));
}

const ASKS: &str = r#"<!doctype html><title>Asks</title>
<button onclick="if (confirm('Leave?')) location.href = '/next'">Leave</button>
<button onclick="document.title = prompt('Name?')">Name</button>
<button onclick="if (confirm('Delete?')) fetch('/delete').then((r) => r.text()).then((t) => { document.title = t })">
Delete</button>"#;

fn asking_site() -> (Server, Release) {
    let (delete, deleted_later) = Reply::page("Deleted").held_after(0);
    let site = serve(vec![
        ("asks".to_string(), vec![Reply::page(ASKS)]),
        ("next".to_string(), vec![Reply::page(NEXT)]),
        ("delete".to_string(), vec![delete]),
    ])
    .unwrap();
    (site, deleted_later)
}

/// Chrome doesn't answer a click while the dialog it opened is open, so the click is said as soon as the dialog opens.
/// Dismissed, the page stays, and accepted, the page it goes to is read.
#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_a_click_opens_is_said_and_answering_it_says_whether_the_page_stayed_or_left() {
    let (site, _deleted_later) = asking_site();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/asks", site.base)).await;
    let numbered = numbers(&tab).await;

    let nothing_open = tab.answer_dialog(true, None, STAYS, by(PATIENT)).await.unwrap();
    let asked = click_at_once(&tab, numbered["Leave"], "dialog click waited out load_begins").await;
    let stayed = tab.answer_dialog(false, None, STAYS, by(PATIENT)).await.unwrap().unwrap();
    tab.click(numbered["Leave"], LOADS, by(PATIENT)).await.unwrap();
    let left = tab.answer_dialog(true, None, LOADS, by(PATIENT)).await.unwrap().unwrap();
    chrome.stop().await;

    assert_eq!(nothing_open, None);
    let dialog = asked.dialog.unwrap();
    assert_eq!((dialog.kind, dialog.message.as_str(), asked.load), (DialogKind::Confirm, "Leave?", Load::SamePage));
    assert_eq!((stayed.load, stayed.dialog, stayed.showing.title.as_str()), (Load::SamePage, None, "Asks"));
    assert_eq!((left.load, left.text.as_deref()), (Load::NewPage, Some("The next page")));
}

/// What's typed in a prompt goes to the page, and what the page fetches once a dialog is answered is waited for, as
/// it is after a click.
#[tokio::test(flavor = "multi_thread")]
async fn answering_a_dialog_says_what_the_page_did_with_the_answer_once_what_it_fetched_came() {
    let (site, deleted_later) = asking_site();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/asks", site.base)).await;
    let numbered = numbers(&tab).await;

    let named = tab.click(numbered["Name"], LOADS, by(PATIENT)).await.unwrap();
    let typed = tab.answer_dialog(true, Some("Ada"), SOON_AFTER, by(PATIENT)).await.unwrap().unwrap();
    tab.click(numbered["Delete"], LOADS, by(PATIENT)).await.unwrap();
    let answering = tab.answer_dialog(true, None, SOON_AFTER, by(PATIENT));
    let deleted = answered_later(&site, "delete", deleted_later, answering).await.unwrap().unwrap();
    chrome.stop().await;

    assert_eq!(named.dialog.map(|dialog| dialog.kind), Some(DialogKind::Prompt));
    assert_eq!((typed.load, typed.showing.title.as_str()), (Load::Changed, "Ada"), "what was typed in the prompt");
    assert_eq!((deleted.load, deleted.showing.title.as_str()), (Load::Changed, "Deleted"));
}

const WHERE: &str = r##"<!doctype html><title>Where</title>
<div style="position: relative; width: 200px"><button onclick="location.href = '/covered'">Covered</button>
<div style="position: absolute; inset: 0; background: white">We use cookies</div></div>
<button disabled>Off</button> <button id="hides">Hides</button> <button id="goes">Goes</button>
<p style="width: 150px; position: relative; line-height: 20px"><a href="#wrapped">a link that wraps onto a second line</a>
<span style="position: absolute; left: 0; top: 0; width: 150px; height: 20px; background: white"></span></p>
<iframe src="FRAME" style="width: 300px; height: 60px"></iframe>
<div style="height: 3000px"></div><a href="/far"><span>Far down</span></a>
<script>addEventListener('message', (said) => { document.title = said.data })</script>"##;

/// A frame from `localhost`, another site than the page's `127.0.0.1`, which tells the page it's in.
const FRAME: &str = r#"<!doctype html><button onclick="parent.postMessage('Paid', '*')">Pay</button>"#;

/// The middle of the link's first line is covered, so it's clicked on its second. A number from before scrolling still
/// clicks its element, and one from before a new page loaded is refused. Pay is in a frame from another site.
#[tokio::test(flavor = "multi_thread")]
async fn a_click_goes_where_its_element_is_the_top_thing_or_says_why_it_cant() {
    let frame = serve(vec![("frame".to_string(), vec![Reply::page(FRAME)])]).unwrap();
    let frame_url = frame.base.replace("127.0.0.1", "localhost") + "/frame";
    let page = serve(vec![
        ("where".to_string(), vec![Reply::page(WHERE.replace("FRAME", &frame_url))]),
        ("far".to_string(), vec![Reply::page("<!doctype html><title>Far</title>")]),
    ])
    .unwrap();
    let address = format!("{}/where", page.base);
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&address).await;
    let numbered = numbers(&tab).await;
    run(&tab, "document.getElementById('hides').style.display = 'none'; document.getElementById('goes').remove()")
        .await
        .unwrap();

    let refused = [
        not_acted(tab.click(numbered["Covered"], STAYS, by(PATIENT)).await),
        not_acted(tab.click(numbered["Off"], STAYS, by(PATIENT)).await),
        not_acted(tab.click(numbered["Hides"], STAYS, by(PATIENT)).await),
        not_acted(tab.click(numbered["Goes"], STAYS, by(PATIENT)).await),
        not_acted(tab.click(ElementNumber(999), STAYS, by(PATIENT)).await),
    ];
    let wrapped = tab.click(numbered["a link that wraps onto a second line"], LOADS, by(PATIENT)).await.unwrap();
    tab.click(numbered["Pay"], STAYS, by(PATIENT)).await.unwrap();
    let paid = waiting::task::wait_ok_async(|| async {
        let title = tab.showing().await.map_err(|e| e.to_string())?.title;
        if title == "Paid" { Ok(title) } else { Err(title) }
    })
    .await;
    let scrolled = tab.scroll(browser::Direction::Down, STAYS, by(PATIENT)).await.unwrap().unwrap();
    let far = tab.click(numbered["Far down"], LOADS, by(PATIENT)).await.unwrap();
    let left = not_acted(tab.click(numbered["Off"], STAYS, by(PATIENT)).await);
    chrome.stop().await;

    assert_eq!(
        refused,
        [
            NotActed::Covered("div \"We use cookies\"".to_string()),
            NotActed::Disabled,
            NotActed::Hidden,
            NotActed::Gone,
            NotActed::Unnumbered(Unnumbered::NeverGiven),
        ]
    );
    assert!(scrolled.0.moved > 0, "{scrolled:?}");
    assert_eq!((far.load, far.showing.title.as_str()), (Load::NewPage, "Far"), "after scrolling");
    assert_eq!(wrapped.showing.address, format!("{address}#wrapped"), "clicked on its second line");
    assert_eq!(paid, "Paid", "clicked in the frame from another site");
    assert_eq!(left, NotActed::Unnumbered(Unnumbered::PageChanged));
}

/// Chrome without a window cancels the dialog for choosing a file as it opens, so the page hears the click and the
/// cancel, and no file. The client refuses each command that would give it one, by name, as `client/tests.rs` shows.
#[tokio::test(flavor = "multi_thread")]
async fn a_click_on_a_file_input_chooses_no_file_and_opens_nothing() {
    let page = r#"<!doctype html><title>Upload</title><input id="file" type="file" aria-label="Upload">
<script>window.heard = []; for (const kind of ['click', 'cancel', 'change', 'input']) {
document.getElementById('file').addEventListener(kind, () => heard.push(kind)); }</script>"#;
    let site = serve(vec![("upload".to_string(), vec![Reply::page(page)])]).unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/upload", site.base)).await;
    let numbered = numbers(&tab).await;

    let clicked = tab.click(numbered["Upload"], SOON_AFTER, by(PATIENT)).await.unwrap();
    let heard = waiting::task::wait_ok_async(|| async {
        let heard = run(&tab, "JSON.stringify([heard, document.getElementById('file').files.length])").await?;
        if heard.as_str().is_some_and(|heard| heard.contains("cancel")) { Ok(heard) } else { Err(heard.to_string()) }
    })
    .await;
    let tabs = chrome.contexts.tabs(tab.context()).len();
    chrome.stop().await;

    assert_eq!((clicked.load, clicked.dialog, clicked.opened), (Load::SamePage, None, Vec::new()));
    assert_eq!(heard, json!(r#"[["click","cancel"],0]"#));
    assert_eq!(tabs, 1);
}

/// Chrome answers nothing still waiting in a tab as it closes, so a script that awaits what never comes answers as its
/// tab goes, rather than once its time is up. Chrome lets a page close only a tab a page opened.
#[tokio::test(flavor = "multi_thread")]
async fn a_script_still_running_as_its_tab_closes_answers_as_it_goes() {
    let page = r#"<!doctype html><title>Opens</title><button onclick="window.open('/opened')">Open</button>"#;
    let site = serve(vec![
        ("opens".to_string(), vec![Reply::page(page)]),
        ("opened".to_string(), vec![Reply::page("<!doctype html><title>Opened</title>")]),
    ])
    .unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/opens", site.base)).await;
    let opened = tab.click(numbers(&tab).await["Open"], LOADS, by(PATIENT)).await.unwrap();
    let opened = chrome.contexts.tab(&opened.opened[0]).unwrap();

    let closing = "() => { setTimeout(() => window.close(), 200); return new Promise(() => {}) }";
    let gone = waiting::task::for_signal(
        "evaluate waited out its deadline after its tab closed",
        opened.evaluate(closing, by(NEVER_WAIT)),
    )
    .await;
    let tabs = chrome.contexts.tabs(tab.context());
    chrome.stop().await;

    assert!(matches!(gone, Err(CommandError::Closed)), "{gone:?}");
    assert_eq!(tabs, [tab], "the tab the page opened closed");
}
