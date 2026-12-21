//! What Chrome does with addresses that aren't `http` or `https`, which the hub's tools refuse, so a test of the hub's
//! check knows where Chrome stops a page by itself and where only the check does.

use browser::{Load, Tab, TabEvents};
use fetching::serving::{Reply, serve};
use serde_json::json;

use super::acting::{PATIENT, STAYS, by};
use super::chrome::{Chrome, LIMIT, run, show};

/// The address of a file of the machine's, in the test's folder, as `file:` names it on each system.
fn file_url(path: &std::path::Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    format!("file:///{}", path.trim_start_matches('/'))
}

/// Subscribes to the tab's CDP events and turns on Chrome's `Log` domain so security refusals arrive on `events`.
async fn security_logs(tab: &Tab) -> TabEvents {
    let events = tab.events();
    tab.send("Log.enable", json!({}), LIMIT).await.unwrap();
    events
}

/// Waits for Chrome to log a security error refusing navigation to `target`, without depending on English wording.
async fn wait_for_security_refusal(events: &mut TabEvents, target: &str) {
    let target = target.trim_end_matches('/');
    waiting::task::for_signal(format!("Chrome security refusal for {target}"), async {
        while let Some(event) = events.recv().await {
            if event.method != "Log.entryAdded" {
                continue;
            }
            let entry = &event.params["entry"];
            if entry["source"] == "security"
                && entry["level"] == "error"
                && entry["text"].as_str().is_some_and(|text| text.contains(target))
            {
                return;
            }
        }
        panic!("tab event stream closed before Chrome refused {target}");
    })
    .await;
}

/// The address of each tab of the tab's context.
async fn shown_beside(tab: &Tab, chrome: &Chrome) -> Vec<String> {
    let mut shown = Vec::new();
    for each in chrome.contexts.tabs(tab.context()) {
        shown.push(each.showing().await.unwrap().address);
    }
    shown
}

/// From a new chat's blank tab and from a page served over `http`, a script sets `location` to each address, and
/// opens it in a new tab with a click's gesture, as a page would. Chrome refuses each, and the tab stays where it was,
/// with no other opened. Each start's tab runs every script, since a refused one leaves it where it was.
#[tokio::test(flavor = "multi_thread")]
async fn chrome_refuses_a_page_sending_a_tab_to_a_file_or_a_chrome_page_from_a_blank_tab_or_a_served_one() {
    let site = serve(vec![("page".to_string(), vec![Reply::page("<!doctype html><title>Served</title>")])]).unwrap();
    let chrome = Chrome::start().await;
    let file = chrome.dir.path().join("hub-file.txt");
    std::fs::write(&file, "the hub's file").unwrap();
    let served = format!("{}/page", site.base);
    let mut seen = Vec::new();

    for start in ["about:blank", served.as_str()] {
        let tab = chrome.tab_showing(start).await;
        let mut events = security_logs(&tab).await;
        let mut ran = Vec::new();
        for to in [file_url(&file), "chrome://version/".to_string()] {
            for script in [format!("location.href = '{to}'; 1"), format!("String(window.open('{to}'))")] {
                ran.push((run(&tab, &script).await, script));
                wait_for_security_refusal(&mut events, &to).await;
            }
        }
        seen.push((start, ran, shown_beside(&tab, &chrome).await));
    }
    chrome.stop().await;

    for (start, ran, shown) in seen {
        assert_eq!(ran.len(), 4, "{ran:?}");
        for (ran, script) in ran {
            let opened_none = if script.starts_with("location") { json!(1) } else { json!("null") };
            assert_eq!(ran, Ok(opened_none), "{script} from {start}");
        }
        assert_eq!(shown, [start.to_string()], "from {start}");
    }
}

/// Clicks a link to a file and one to a `chrome:` page, each in the tab and in a new one, from a tab at `start`, or at
/// a served page for `None`. Returns where it started, what each click said it did, and what each of the context's
/// tabs shows after.
async fn clicked_from(start: Option<&str>) -> (String, Vec<(String, Load)>, Vec<String>) {
    let site = serve(vec![("page".to_string(), vec![Reply::page("<!doctype html><title>Served</title>")])]).unwrap();
    let chrome = Chrome::start().await;
    let file = chrome.dir.path().join("hub-file.txt");
    std::fs::write(&file, "the hub's file").unwrap();
    let start = start.map_or_else(|| format!("{}/page", site.base), str::to_string);
    let targets = [file_url(&file), "chrome://version/".to_string()];
    let links: String = targets
        .each_ref()
        .map(|to| format!(r#"<a href="{to}">{to}</a> <a href="{to}" target="_blank">{to} in a new tab</a>"#))
        .concat();

    let tab = chrome.tab_showing(&start).await;
    let mut events = security_logs(&tab).await;
    run(&tab, &format!("document.body.innerHTML = '{links}'")).await.unwrap();
    let mut clicked = Vec::new();
    for element in tab.elements(by(PATIENT)).await.unwrap().unwrap() {
        let target = targets.iter().find(|to| element.name.starts_with(to.as_str())).unwrap();
        clicked.push((element.name, tab.click(element.number, STAYS, by(PATIENT)).await.unwrap().load));
        wait_for_security_refusal(&mut events, target).await;
    }
    let shown = shown_beside(&tab, &chrome).await;
    chrome.stop().await;
    (start, clicked, shown)
}

/// The same, for a person's click on a link to each, in the tab or in a new one. A blank tab's page is given the links
/// by a script, as a page it opened could.
#[tokio::test(flavor = "multi_thread")]
async fn chrome_refuses_a_click_on_a_link_to_a_file_or_a_chrome_page_from_a_blank_tab() {
    let (start, clicked, shown) = clicked_from(Some("about:blank")).await;

    assert_eq!(clicked.len(), 4, "{clicked:?}");
    assert!(clicked.iter().all(|(_, load)| *load == Load::SamePage), "{clicked:?}");
    assert_eq!(shown, [start]);
}

#[tokio::test(flavor = "multi_thread")]
async fn chrome_refuses_a_click_on_a_link_to_a_file_or_a_chrome_page_from_a_served_page() {
    let (start, clicked, shown) = clicked_from(None).await;

    assert_eq!(clicked.len(), 4, "{clicked:?}");
    assert!(clicked.iter().all(|(_, load)| *load == Load::SamePage), "{clicked:?}");
    assert_eq!(shown, [start]);
}

/// Chrome opens a file when it's asked to, so a tab that showed one once can go back to it, even from a page served
/// over `http`, by the history a page reaches with `history.back()`.
#[tokio::test(flavor = "multi_thread")]
async fn chrome_opens_a_file_its_asked_to_and_a_served_page_can_go_back_to_it() {
    // Have the page go back once we've seen it. Asking Chrome to evaluate history.back() can unload the
    // document before Chrome answers the evaluation.
    let page = Reply::page(
        r"<!doctype html><script>
fetch('/back').then(response => response.text()).then(() => history.back());
</script>",
    );
    let (back, go_back) = Reply::file("back").held_after(0);
    let site = serve(vec![("page".to_string(), vec![page]), ("back".to_string(), vec![back])]).unwrap();
    let chrome = Chrome::start().await;
    let file = chrome.dir.path().join("hub-file.txt");
    std::fs::write(&file, "the hub's file").unwrap();
    let tab = chrome.tab_showing(&file_url(&file)).await;

    let opened = run(&tab, "document.body.innerText").await;
    show(&tab, &format!("{}/page", site.base)).await;
    go_back.now();
    let back = waiting::task::until_ok_async(PATIENT, || async {
        let showing = tab.showing().await.map_err(|e| e.to_string())?;
        if showing.address.starts_with("file:") { Ok(showing) } else { Err(format!("{showing:?}")) }
    })
    .await;
    chrome.stop().await;

    assert_eq!(opened, Ok(json!("the hub's file")));
    assert_eq!(back.address, file_url(&file));
}
