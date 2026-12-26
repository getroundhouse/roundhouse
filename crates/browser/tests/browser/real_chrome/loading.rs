use std::time::Duration;

use browser::{Challenge, DialogKind, Evaluated, Load, Refusal};
use fetching::serving::{NOWHERE, Reply, serve};
use tokio::time::Instant;

use super::acting::{NEVER_WAIT, STAYS, answered_later, click_at_once, numbers};
use super::chrome::{Chrome, READ, openable, show};

/// Far longer than any page here takes, so a test that waits it out fails as one that took too long.
const PATIENT: Duration = Duration::from_secs(8);

fn by(after: Duration) -> Instant {
    Instant::now() + after
}

const FIRST: &str = r#"<!doctype html><title>First</title>
<h1>Results</h1><p>Some <b>bold</b> words and <a href="/second">the second page</a>.</p>
<ul><li>One</li><li>Two</li></ul><p style="display: none">Hidden words</p><script>var notShown = 1</script>"#;

/// The text keeps each link's address, which `innerText` leaves out, and leaves out what isn't shown. Chrome kept the
/// first page, and says nothing of its network as it shows it again, so going back to it waits for none.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_opened_says_its_title_and_text_with_links_and_going_back_returns_to_the_one_before() {
    let site = serve(vec![
        ("first".to_string(), vec![Reply::page(FIRST)]),
        ("second".to_string(), vec![Reply::page("<!doctype html><title>Second</title><p>The second")]),
    ])
    .unwrap();
    let chrome = Chrome::start().await;
    let context = chrome.contexts.open().await.unwrap();
    let tab = chrome.contexts.open_tab(&context).await.unwrap();

    let first = tab.navigate(&openable(&format!("{}/first", site.base)), READ, by(PATIENT)).await.unwrap();
    show(&tab, &format!("{}/second", site.base)).await;
    let previous = tab.previous(by(PATIENT)).await.unwrap().unwrap();
    let back = tab.go_back_to(&previous, READ, by(PATIENT)).await.unwrap();
    let restored_quiet = tab.is_quiet();
    let blank = chrome.contexts.open_tab(&context).await.unwrap();
    let nothing_before = blank.previous(by(PATIENT)).await.unwrap();
    chrome.stop().await;

    assert_eq!((first.load, first.showing.title.as_str()), (Load::NewPage, "First"));
    let text = first.text.unwrap();
    assert_eq!(text, "Results\nSome bold words and [the second page](/second) .\n- One\n- Two");
    assert_eq!((first.dialog, first.challenge, first.refused, first.opened), (None, None, None, Vec::new()));
    assert_eq!(previous.url, format!("{}/first", site.base));
    assert_eq!((back.load, back.showing.address), (Load::NewPage, format!("{}/first", site.base)));
    assert!(back.text.unwrap().starts_with("Results"));
    assert!(restored_quiet, "bfcache restore should mark the page quiet instead of waiting for network idle");
    assert_eq!(site.asked().iter().filter(|asked| *asked == "first").count(), 1, "kept, rather than asked for again");
    assert_eq!(nothing_before, None, "a new tab's blank page is its first");
}

/// A link on the page's site is given by its path, one on another site whole, and one past the limit cut, so most of a
/// page's text is its words rather than its links' addresses. One the browser can't read is given as it's written.
#[tokio::test(flavor = "multi_thread")]
async fn a_links_address_is_its_path_on_the_pages_site_and_one_too_long_is_cut() {
    let long = "x".repeat(200);
    let page = format!(
        r#"<!doctype html><title>Links</title><a href="/item?id=7#reviews">On the site</a>
<a href="http://localhost:9/elsewhere?q=1">Elsewhere</a><a href="/search?q={long}">Long</a>
<a href="http://localhost:9/{long}">Long elsewhere</a> <a href="http://[::1">Unread</a>"#
    );
    let site = serve(vec![("links".to_string(), vec![Reply::page(page)])]).unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.blank_tab().await;

    let read = tab.navigate(&openable(&format!("{}/links", site.base)), READ, by(PATIENT)).await.unwrap();
    chrome.stop().await;

    let cut = |address: &str| format!("{}…", &address[..READ.longest_address]);
    let expected = [
        "[On the site](/item?id=7#reviews)".to_string(),
        "[Elsewhere](http://localhost:9/elsewhere?q=1)".to_string(),
        format!("[Long]({})", cut(&format!("/search?q={long}"))),
        format!("[Long elsewhere]({})", cut(&format!("http://localhost:9/{long}"))),
        "[Unread](http://[::1)".to_string(),
    ];
    assert_eq!(read.text.unwrap(), expected.join(" "));
}

/// As Cloudflare's does, the challenge answers 403, holds still while it works, and then loads the page behind it. It
/// holds for 2 seconds, since a page is first read once its network has gone quiet, about half a second after it
/// loads, and a challenge that has gone by then is never seen.
const CHALLENGE: &str = r"<!doctype html><title>Just a moment...</title><p>Performing security verification.</p>
<script>setTimeout(() => location.reload(), 2000)</script>";

#[tokio::test(flavor = "multi_thread")]
async fn a_challenge_that_goes_after_a_while_is_waited_out_and_the_page_behind_it_returned() {
    let behind = "<!doctype html><title>Behind</title><p>What the challenge kept";
    let site =
        serve(vec![("guarded".to_string(), vec![Reply::page_with("403 Forbidden", CHALLENGE), Reply::page(behind)])])
            .unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.blank_tab().await;

    let acted = tab.navigate(&openable(&format!("{}/guarded", site.base)), READ, by(PATIENT)).await.unwrap();
    chrome.stop().await;

    assert_eq!((acted.challenge, acted.refused), (Some(Challenge::WaitedOut), None));
    assert_eq!((acted.load, acted.showing.title.as_str()), (Load::NewPage, "Behind"));
    assert_eq!(acted.text.as_deref(), Some("What the challenge kept"));
}

/// The call answers by its time with the challenge still there, rather than taking the rest of the page for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_challenge_still_there_when_the_time_is_up_is_said_and_a_refusal_is_said_with_its_status() {
    let stays = CHALLENGE.replace("location.reload()", "1");
    let site = serve(vec![
        ("guarded".to_string(), vec![Reply::page_with("403 Forbidden", stays)]),
        (
            "refused".to_string(),
            vec![Reply::page_with("403 Forbidden", "<title>Access Denied</title><p>Access Denied")],
        ),
        ("busy".to_string(), vec![Reply::page_with("429 Too Many Requests", "<title>Slow down</title><p>Later")]),
    ])
    .unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.blank_tab().await;

    let guarded = waiting::task::for_signal(
        "challenge navigation waited past its deadline",
        tab.navigate(&openable(&format!("{}/guarded", site.base)), READ, by(Duration::from_secs(3))),
    )
    .await
    .unwrap();
    let refused = tab.navigate(&openable(&format!("{}/refused", site.base)), READ, by(PATIENT)).await.unwrap();
    let busy = tab.navigate(&openable(&format!("{}/busy", site.base)), READ, by(PATIENT)).await.unwrap();
    chrome.stop().await;

    assert_eq!((guarded.challenge, guarded.refused), (Some(Challenge::StillThere), None));
    assert_eq!((refused.refused, refused.challenge), (Some(Refusal { status: Some(403) }), None));
    assert_eq!(busy.refused, Some(Refusal { status: Some(429) }));
}

/// A page whose body never ends, as one that streams does, and one that can't be reached. Just after a load fails, the
/// tab's address is empty, and a moment later it's the address that failed.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_still_loading_when_the_time_is_up_says_so_with_what_it_shows_and_one_that_fails_says_why() {
    let (held, release) = Reply::page("<!doctype html><title>Slow</title><p>The start</p><p>The end").held_after(50);
    let after = Reply::page("<!doctype html><title>After</title>");
    let site = serve(vec![("slow".to_string(), vec![held]), ("after".to_string(), vec![after])]).unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.blank_tab().await;

    let slow = waiting::task::for_signal(
        "slow page navigation waited past its deadline",
        tab.navigate(&openable(&format!("{}/slow", site.base)), READ, by(Duration::from_secs(3))),
    )
    .await
    .unwrap();
    release.now();
    let failed = tab.navigate(&openable(&format!("{NOWHERE}/")), READ, by(PATIENT)).await.unwrap();
    let showing = waiting::task::wait_ok_async(|| async {
        let address = tab.showing().await.map_err(|e| e.to_string())?.address;
        if address.is_empty() { Err("the tab's address is still empty".to_string()) } else { Ok(address) }
    })
    .await;
    let left = tab.navigate(&openable(&format!("{}/after", site.base)), READ, by(PATIENT)).await.unwrap();
    chrome.stop().await;

    assert_eq!((slow.load, slow.text.as_deref()), (Load::StillLoading, Some("The start")));
    let Load::Failed(why) = failed.load else { panic!("it loaded: {failed:?}") };
    assert!(why.starts_with("net::ERR_"), "{why}");
    assert_eq!(failed.text, None);
    assert_eq!(showing, format!("{NOWHERE}/"));
    assert_eq!((left.load, left.showing.title.as_str()), (Load::NewPage, "After"));
}

/// Nothing run in a page answers while a dialog holds it, so a call says the dialog is open rather than waiting.
#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_a_page_opens_is_said_and_nothing_waits_behind_it() {
    let page = "<!doctype html><title>Asking</title><script>alert('Welcome back')</script><p>Behind the dialog";
    let site = serve(vec![("asking".to_string(), vec![Reply::page(page)])]).unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.blank_tab().await;

    let asking = waiting::task::for_signal(
        "navigate waited behind dialog",
        tab.navigate(&openable(&format!("{}/asking", site.base)), READ, by(NEVER_WAIT)),
    )
    .await
    .unwrap();
    let evaluated = waiting::task::for_signal("evaluate waited behind dialog", tab.evaluate("() => 1", by(NEVER_WAIT)))
        .await
        .unwrap();
    let elements = waiting::task::for_signal("elements waited behind dialog", tab.elements(by(NEVER_WAIT))).await;
    chrome.stop().await;

    let dialog = asking.dialog.unwrap();
    assert_eq!((dialog.kind, dialog.message.as_str()), (DialogKind::Alert, "Welcome back"));
    assert_eq!((asking.showing.title.as_str(), asking.text), ("Asking", None));
    assert_eq!(evaluated, Evaluated::DialogOpen);
    assert_eq!(elements.unwrap(), None, "the accessibility tree waits behind it too");
}

/// Three held fetches keep Chrome from reporting networkAlmostIdle. The tab forgets them at the start of the
/// click, so the button starts a separate fetch.
const BUSY: &str = r#"<!doctype html><title>Busy</title><p>Always fetching</p>
<button onclick="fetch('/clicked')">Nothing</button>
<script>for (const n of [1, 2, 3]) fetch('/open?' + n);</script>"#;

#[tokio::test(start_paused = true)]
async fn a_page_with_open_requests_loads_and_accepts_a_click_that_starts_another() {
    let (open, release) = Reply::page("Never sent").held_after(0);
    let site = serve(vec![
        ("busy".to_string(), vec![Reply::page(BUSY)]),
        ("open".to_string(), vec![open.clone()]),
        ("clicked".to_string(), vec![open]),
    ])
    .unwrap();
    // A blocking receive keeps Tokio from advancing to the next timer while real Chrome answers over the pipe.
    let (done, received) = std::sync::mpsc::channel();
    let clock = tokio::task::spawn_blocking(move || received.recv_timeout(waiting::LIMIT));
    let chrome = Chrome::start().await;
    let tab = chrome.blank_tab().await;
    let to = openable(&format!("{}/busy", site.base));
    let mut events = tab.events();

    let loading = tab.navigate(&to, READ, by(Duration::from_secs(4)));
    let frame = async {
        // Fetches and visible text can precede the end of the load.
        observe(&mut events, "Page.frameNavigated", |p| p["frame"]["url"] == to.as_str()).await;
        observe(&mut events, "Page.frameStoppedLoading", |p| p["frameId"] == tab.target().0).await;
        tokio::time::advance(Duration::from_secs(2)).await;
    };
    let loaded = tokio::join!(loading, frame).0.unwrap();
    assert!(!tab.is_quiet());
    let numbered = numbers(&tab).await;
    let clicking = tab.click(numbered["Nothing"], STAYS, by(Duration::from_millis(2500)));
    let request = async {
        let url = format!("{}/clicked", site.base);
        observe(&mut events, "Network.requestWillBeSent", |p| p["request"]["url"] == url).await;
        tokio::time::advance(Duration::from_millis(500)).await;
    };
    let clicked = tokio::join!(clicking, request).0.unwrap();
    done.send(()).unwrap();
    clock.await.unwrap().unwrap();
    tokio::time::resume();
    waiting::task::wait("three page requests and the button's request", || {
        let asked = site.asked();
        asked.iter().filter(|path| *path == "open").count() == 3 && asked.iter().any(|path| path == "clicked")
    })
    .await;
    chrome.stop().await;
    release.now();

    assert_eq!((loaded.load, loaded.text.as_deref()), (Load::NewPage, Some("Always fetching\nNothing")));
    assert_eq!((clicked.load, clicked.text), (Load::SamePage, None));
}

async fn observe(events: &mut browser::TabEvents, method: &str, matches: impl Fn(&serde_json::Value) -> bool) {
    waiting::task::for_signal(method, async {
        while let Some(event) = events.recv().await {
            if event.method == method && matches(&event.params) {
                return;
            }
        }
        panic!("the tab closed before {method}");
    })
    .await;
}

/// The page saves with a request, and goes to another page once all of the answer has come, which the site holds
/// past the click's wait for a load to begin, so it goes as the click waits for the page's network to go quiet.
const SAVES: &str = r#"<!doctype html><title>Saving</title><button onclick="save()">Save</button><script>
const save = () => fetch('/save', { method: 'POST' }).then((r) => r.text()).then(() => { location.href = '/saved' });
</script>"#;

#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_goes_to_another_while_a_click_waits_for_its_network_says_the_page_it_went_to() {
    let (save, saved_later) = Reply::page("Saved").held_after(0);
    let site = serve(vec![
        ("saves".to_string(), vec![Reply::page(SAVES)]),
        ("save".to_string(), vec![save]),
        ("saved".to_string(), vec![Reply::page("<!doctype html><title>Saved</title><p>Your changes are saved")]),
    ])
    .unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/saves", site.base)).await;
    let numbered = numbers(&tab).await;

    let clicking = tab.click(numbered["Save"], STAYS, by(PATIENT));
    let saving = answered_later(&site, "save", saved_later, clicking).await.unwrap();
    chrome.stop().await;

    assert_eq!(
        (saving.load, saving.showing.title.as_str(), saving.text.as_deref()),
        (Load::NewPage, "Saved", Some("Your changes are saved"))
    );
}

const STOPS: &str = r##"<!doctype html><title>Stops</title>
<a href="#below">Below</a> <a href="/nocontent">No content</a>
<div id="below" style="margin-top: 2000px">The end</div>"##;

/// A click on a link answered with 204, or on one to a part of the page, starts a load and stops it within
/// milliseconds, so it's said as soon as it stops, not once the wait for a load has passed.
#[tokio::test(flavor = "multi_thread")]
async fn a_click_whose_load_stops_at_once_says_so_at_once() {
    let site = serve(vec![
        ("stops".to_string(), vec![Reply::page(STOPS)]),
        ("nocontent".to_string(), vec![Reply::page_with("204 No Content", "")]),
    ])
    .unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_showing(&format!("{}/stops", site.base)).await;
    let numbered = numbers(&tab).await;

    let no_content = click_at_once(&tab, numbered["No content"], "204 click waited out load_begins").await;
    let below = click_at_once(&tab, numbered["Below"], "fragment click waited out load_begins").await;
    chrome.stop().await;

    assert_eq!(no_content.load, Load::SamePage);
    assert_eq!(
        (below.load, below.showing.address, below.text),
        (Load::Changed, format!("{}/stops#below", site.base), None)
    );
}
