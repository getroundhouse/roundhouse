use std::time::Duration;

use browser::{Challenge, DialogKind, Evaluated, Load, Refusal};
use fetching::serving::{NOWHERE, Reply, serve};
use tokio::time::Instant;

use super::chrome::{Chrome, READ, show};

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

    let first = tab.navigate(&format!("{}/first", site.base), READ, by(PATIENT)).await.unwrap();
    show(&tab, &format!("{}/second", site.base)).await;
    let previous = tab.previous(by(PATIENT)).await.unwrap().unwrap();
    let started = Instant::now();
    let back = tab.go_back_to(&previous, READ, by(PATIENT)).await.unwrap();
    let took = started.elapsed();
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
    assert!(took < Duration::from_millis(2500), "going back took {took:?}, as long as a page's network is waited for");
    assert_eq!(nothing_before, None, "a new tab's blank page is its first");
}

/// A link on the page's site is given by its path, one on another site whole, and one past the limit cut, so most of a
/// page's text is its words rather than its links' addresses.
#[tokio::test(flavor = "multi_thread")]
async fn a_links_address_is_its_path_on_the_pages_site_and_one_too_long_is_cut() {
    let long = "x".repeat(200);
    let page = format!(
        r#"<!doctype html><title>Links</title><a href="/item?id=7#reviews">On the site</a>
<a href="http://localhost:9/elsewhere?q=1">Elsewhere</a><a href="/search?q={long}">Long</a>
<a href="http://localhost:9/{long}">Long elsewhere</a>"#
    );
    let site = serve(vec![("links".to_string(), vec![Reply::page(page)])]).unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_at("about:blank").await;

    let read = tab.navigate(&format!("{}/links", site.base), READ, by(PATIENT)).await.unwrap();
    chrome.stop().await;

    let cut = |address: &str| format!("{}…", &address[..READ.longest_address]);
    let expected = [
        "[On the site](/item?id=7#reviews)".to_string(),
        "[Elsewhere](http://localhost:9/elsewhere?q=1)".to_string(),
        format!("[Long]({})", cut(&format!("/search?q={long}"))),
        format!("[Long elsewhere]({})", cut(&format!("http://localhost:9/{long}"))),
    ];
    assert_eq!(read.text.unwrap(), expected.join(" "));
}

/// As Cloudflare's does, the challenge answers 403, holds still while it works, and then loads the page behind it.
const CHALLENGE: &str = r"<!doctype html><title>Just a moment...</title><p>Performing security verification.</p>
<script>setTimeout(() => location.reload(), 1000)</script>";

#[tokio::test(flavor = "multi_thread")]
async fn a_challenge_that_goes_after_a_while_is_waited_out_and_the_page_behind_it_returned() {
    let behind = "<!doctype html><title>Behind</title><p>What the challenge kept";
    let site =
        serve(vec![("guarded".to_string(), vec![Reply::page_with("403 Forbidden", CHALLENGE), Reply::page(behind)])])
            .unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_at("about:blank").await;

    let acted = tab.navigate(&format!("{}/guarded", site.base), READ, by(PATIENT)).await.unwrap();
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
    let tab = chrome.tab_at("about:blank").await;

    let started = Instant::now();
    let guarded = tab.navigate(&format!("{}/guarded", site.base), READ, by(Duration::from_secs(3))).await.unwrap();
    let took = started.elapsed();
    let refused = tab.navigate(&format!("{}/refused", site.base), READ, by(PATIENT)).await.unwrap();
    let busy = tab.navigate(&format!("{}/busy", site.base), READ, by(PATIENT)).await.unwrap();
    chrome.stop().await;

    assert_eq!((guarded.challenge, guarded.refused), (Some(Challenge::StillThere), None));
    assert!(took < Duration::from_secs(3), "it took {took:?}");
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
    let tab = chrome.tab_at("about:blank").await;

    let started = Instant::now();
    let slow = tab.navigate(&format!("{}/slow", site.base), READ, by(Duration::from_secs(3))).await.unwrap();
    let took = started.elapsed();
    release.now();
    let failed = tab.navigate(&format!("{NOWHERE}/"), READ, by(PATIENT)).await.unwrap();
    waiting::task::for_what_mustnt_happen(Duration::from_millis(500)).await;
    let showing = tab.showing().await.unwrap();
    let left = tab.navigate(&format!("{}/after", site.base), READ, by(PATIENT)).await.unwrap();
    chrome.stop().await;

    assert_eq!((slow.load, slow.text.as_deref()), (Load::StillLoading, Some("The start")));
    assert!(took < Duration::from_secs(3), "it took {took:?}");
    let Load::Failed(why) = failed.load else { panic!("it loaded: {failed:?}") };
    assert!(why.starts_with("net::ERR_"), "{why}");
    assert_eq!(failed.text, None);
    assert_eq!(showing.address, format!("{NOWHERE}/"));
    assert_eq!((left.load, left.showing.title.as_str()), (Load::NewPage, "After"));
}

/// Nothing run in a page answers while a dialog holds it, so a call says the dialog is open rather than waiting.
#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_a_page_opens_is_said_and_nothing_waits_behind_it() {
    let page = "<!doctype html><title>Asking</title><script>alert('Welcome back')</script><p>Behind the dialog";
    let site = serve(vec![("asking".to_string(), vec![Reply::page(page)])]).unwrap();
    let chrome = Chrome::start().await;
    let tab = chrome.tab_at("about:blank").await;

    let started = Instant::now();
    let asking = tab.navigate(&format!("{}/asking", site.base), READ, by(PATIENT)).await.unwrap();
    let evaluated = tab.evaluate("() => 1", by(PATIENT)).await.unwrap();
    let elements = tab.elements(by(Duration::from_secs(2))).await;
    let took = started.elapsed();
    chrome.stop().await;

    let dialog = asking.dialog.unwrap();
    assert_eq!((dialog.kind, dialog.message.as_str()), (DialogKind::Alert, "Welcome back"));
    assert_eq!((asking.showing.title.as_str(), asking.text), ("Asking", None));
    assert_eq!(evaluated, Evaluated::DialogOpen);
    assert_eq!(elements.unwrap(), None, "the accessibility tree waits behind it too");
    assert!(took < PATIENT / 2, "it took {took:?}");
}
