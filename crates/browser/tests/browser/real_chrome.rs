//! Chrome for Testing itself, as the hub runs it. CI fetches the build and starts it once before the tests, with
//! `cargo run -p browser --example chrome_for_tests`, so the test only starts it. Run alone, it fetches the build.

use std::path::{Path, PathBuf};
use std::time::Duration;

use browser::testing::builds_for_tests;
use browser::{Browser, Client, SessionId};
use fetching::serving::{Reply, serve};
use serde_json::{Value, json};

const LIMIT: Duration = Duration::from_secs(10);

/// Reads, as the page and as a frame from another site, what a page can tell the browser by.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_and_a_frame_from_another_site_see_chrome_with_a_window_and_not_automation() {
    let builds = builds_for_tests().unwrap();
    let ensuring = builds.clone();
    tokio::task::spawn_blocking(move || ensuring.ensure()).await.unwrap().unwrap();
    // `localhost` is another site than `127.0.0.1`, which another port of isn't.
    let frame = serve(vec![("frame.html".to_string(), vec![Reply::page(FRAME)])]).unwrap();
    let frame_url = frame.base.replace("127.0.0.1", "localhost") + "/frame.html";
    let page = serve(vec![("page.html".to_string(), vec![Reply::page(PAGE.replace("FRAME", &frame_url))])]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join("profile");
    let (browser, _events) = Browser::start(&builds, &profile, &dir.path().join("browser.log")).await.unwrap();
    let build = builds.installed().unwrap().into_iter().find(|build| build.version() == browser.version()).unwrap();

    let session = opened(browser.client(), &format!("{}/page.html", page.base)).await;
    let seen = waiting::task::until_ok_async(LIMIT, || seen(browser.client(), &session)).await;
    browser.stop().await;

    let user_agent = seen["page"]["userAgent"].as_str().unwrap();
    assert!(!user_agent.contains("Headless"), "{user_agent}");
    assert!(user_agent.contains(&format!("Chrome/{}.0.0.0", build.version().major())), "{user_agent}");
    assert!(user_agent.contains(THIS_SYSTEM), "{user_agent}");
    assert_eq!(seen["frame"]["userAgent"], user_agent);
    assert_eq!((&seen["page"]["webdriver"], &seen["frame"]["webdriver"]), (&json!(false), &json!(false)));
    assert_eq!(seen["page"]["window"], json!([1440, 900]));
    assert!(
        page.asked().iter().any(|asked| asked == "page.html") && frame.asked() == ["frame.html"],
        "{:?}",
        page.asked()
    );
    let sent = [page.requests(), frame.requests()].concat();
    let sent: Vec<_> =
        sent.iter().map(|request| request.lines().find_map(|line| line.strip_prefix("User-Agent: "))).collect();
    assert!(sent.iter().all(|sent| *sent == Some(user_agent)), "as each was asked for: {sent:?}");
    // Chrome's helpers can go a moment after it.
    waiting::task::until(LIMIT, "Chrome's processes are still running", || left_running(&build.program()).is_empty())
        .await;
    assert!(!profile.exists());
}

const PAGE: &str = r#"<!doctype html>
<script>addEventListener("message", (said) => { window.fromFrame = said.data })</script>
<iframe src="FRAME"></iframe>"#;

const FRAME: &str = r#"<!doctype html>
<script>parent.postMessage({ userAgent: navigator.userAgent, webdriver: navigator.webdriver }, "*")</script>"#;

/// What the page reads once the frame has said what it reads.
const SEEN: &str = r"window.fromFrame && JSON.stringify({
    page: { userAgent: navigator.userAgent, webdriver: navigator.webdriver, window: [outerWidth, outerHeight] },
    frame: window.fromFrame,
})";

/// Each system's word in Chrome's user agent.
#[cfg(target_os = "macos")]
const THIS_SYSTEM: &str = "Macintosh";
#[cfg(target_os = "linux")]
const THIS_SYSTEM: &str = "Linux";
#[cfg(target_os = "windows")]
const THIS_SYSTEM: &str = "Windows";

/// Opens `url` in a window of a new browser context, as the hub's sessions will, and attaches to it.
async fn opened(client: &Client, url: &str) -> SessionId {
    let send = |method, params| client.send(method, params, None, LIMIT);
    let context = send("Target.createBrowserContext", json!({})).await.unwrap()["browserContextId"].clone();
    let opening = json!({ "url": url, "browserContextId": context, "newWindow": true });
    let target = send("Target.createTarget", opening).await.unwrap()["targetId"].clone();
    let attached = send("Target.attachToTarget", json!({ "targetId": target, "flatten": true })).await.unwrap();
    SessionId(attached["sessionId"].as_str().unwrap().to_string())
}

async fn seen(client: &Client, session: &SessionId) -> Result<Value, String> {
    let evaluate = json!({ "expression": SEEN, "returnByValue": true });
    let evaluated = client.send("Runtime.evaluate", evaluate, Some(session), LIMIT).await.map_err(|e| e.to_string())?;
    let said =
        evaluated["result"]["value"].as_str().ok_or_else(|| format!("the frame hasn't said yet: {evaluated}"))?;
    serde_json::from_str(said).map_err(|e| e.to_string())
}

/// Every process of the build's still running: Chrome's helpers and crash handler are programs in its folder too.
#[cfg(unix)]
fn left_running(program: &Path) -> Vec<String> {
    let folder = build_folder(program);
    let listed = std::process::Command::new("ps").args(["-ax", "-o", "command="]).output().unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout);
    listed.lines().filter(|command| command.contains(folder.to_str().unwrap())).map(str::to_string).collect()
}

#[cfg(windows)]
fn left_running(program: &Path) -> Vec<String> {
    let running = process::running_in(&build_folder(program));
    running.into_iter().map(|running| running.program.display().to_string()).collect()
}

/// The folder named for the build's version, which the program is a few folders inside.
fn build_folder(program: &Path) -> PathBuf {
    let named_for_a_version = |folder: &&Path| {
        folder.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.parse::<browser::Version>().is_ok())
    };
    program.ancestors().find(named_for_a_version).unwrap().to_path_buf()
}
