use fetching::serving::{Reply, serve};
use serde_json::{Value, json};

use super::chrome::{Chrome, LIMIT, run, visit};

/// Reads, as the page and as a frame from another site, what a page can tell the browser by.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_and_a_frame_from_another_site_see_chrome_with_a_window_and_not_automation() {
    // `localhost` is another site than `127.0.0.1`, which another port of isn't.
    let frame = serve(vec![("frame.html".to_string(), vec![Reply::page(FRAME)])]).unwrap();
    let frame_url = frame.base.replace("127.0.0.1", "localhost") + "/frame.html";
    let page = serve(vec![("page.html".to_string(), vec![Reply::page(PAGE.replace("FRAME", &frame_url))])]).unwrap();
    let chrome = Chrome::start().await;
    let major = chrome.browser.version().major();

    let tab = chrome.tab_at(&format!("{}/page.html", page.base)).await;
    let seen = waiting::task::until_ok_async(LIMIT, || seen(&tab)).await;
    chrome.stop().await;

    let user_agent = seen["page"]["userAgent"].as_str().unwrap();
    assert!(!user_agent.contains("Headless"), "{user_agent}");
    assert!(user_agent.contains(&format!("Chrome/{major}.0.0.0")), "{user_agent}");
    assert!(user_agent.contains(THIS_SYSTEM), "{user_agent}");
    assert_eq!(seen["frame"]["userAgent"], user_agent);
    assert_eq!((&seen["page"]["webdriver"], &seen["frame"]["webdriver"]), (&json!(false), &json!(false)));
    assert_eq!(seen["page"]["window"], json!([1440, 900]));
    let screen = json!([1920, 1080]);
    let screens = (&seen["page"]["screen"], &seen["frame"]["screen"]);
    assert_eq!(screens, (&screen, &screen));
    let fits = seen["page"]["windowFits"].clone();
    assert_eq!(fits, json!(true), "the window runs past the screen's edge: {}", seen["page"]);
    assert!(
        page.asked().iter().any(|asked| asked == "page.html") && frame.asked() == ["frame.html"],
        "{:?}",
        page.asked()
    );
    let sent = [page.requests(), frame.requests()].concat();
    let sent: Vec<_> =
        sent.iter().map(|request| request.lines().find_map(|line| line.strip_prefix("User-Agent: "))).collect();
    assert!(sent.iter().all(|sent| *sent == Some(user_agent)), "as each was asked for: {sent:?}");
}

const PAGE: &str = r#"<!doctype html>
<script>addEventListener("message", (said) => { window.fromFrame = said.data })</script>
<iframe src="FRAME"></iframe>"#;

const FRAME: &str = r#"<!doctype html>
<script>parent.postMessage({
    userAgent: navigator.userAgent, webdriver: navigator.webdriver, screen: [screen.width, screen.height],
}, "*")</script>"#;

/// What the page reads once the frame has said what it reads.
const SEEN: &str = r"window.fromFrame && JSON.stringify({
    page: {
        userAgent: navigator.userAgent,
        webdriver: navigator.webdriver,
        window: [outerWidth, outerHeight],
        screen: [screen.width, screen.height],
        windowFits: screenX + outerWidth <= screen.width && screenY + outerHeight <= screen.height,
    },
    frame: window.fromFrame,
})";

/// Each system's word in Chrome's user agent.
#[cfg(target_os = "macos")]
const THIS_SYSTEM: &str = "Macintosh";
#[cfg(target_os = "linux")]
const THIS_SYSTEM: &str = "Linux";
#[cfg(target_os = "windows")]
const THIS_SYSTEM: &str = "Windows";

async fn seen(tab: &browser::Tab) -> Result<Value, String> {
    let said = run(tab, SEEN).await?;
    let said = said.as_str().ok_or_else(|| format!("the frame hasn't said yet: {said}"))?;
    serde_json::from_str(said).map_err(|e| e.to_string())
}

/// A chat's tab is seldom the one in front, since each opens in a separate window and its pages can open more, so this
/// one is behind another that opened after it.
#[tokio::test(flavor = "multi_thread")]
async fn a_screenshot_of_a_tab_behind_another_is_of_what_fits_in_its_window_and_it_says_what_it_shows() {
    let site = serve(vec![
        ("older".to_string(), vec![Reply::page("<!doctype html><title>Older</title><p>Older")]),
        ("newer".to_string(), vec![Reply::page("<!doctype html><title>Newer</title><p>Newer")]),
    ])
    .unwrap();
    let chrome = Chrome::start().await;
    let context = chrome.contexts.open().await.unwrap();
    let older = chrome.contexts.open_tab(&context).await.unwrap();
    visit(&older, &format!("{}/older", site.base)).await;
    let newer = chrome.contexts.open_tab(&context).await.unwrap();
    visit(&newer, &format!("{}/newer", site.base)).await;
    let loaded = || async {
        let showing = older.showing().await.map_err(|e| e.to_string())?;
        if showing.title == "Older" { Ok(showing) } else { Err(format!("it shows {showing:?}")) }
    };
    let showing = waiting::task::until_ok_async(LIMIT, loaded).await;

    let window = run(&older, "[innerWidth * devicePixelRatio, innerHeight * devicePixelRatio]").await.unwrap();
    let shot = older.screenshot().await;
    chrome.stop().await;

    let png = shot.unwrap().unwrap().png;
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let number = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    // The first chunk is the header, whose first fields are the width and the height.
    assert_eq!((&png[12..16], json!([number(16), number(20)])), (&b"IHDR"[..], window));
    assert_eq!(showing, browser::Showing { title: "Older".into(), address: format!("{}/older", site.base) });
}
