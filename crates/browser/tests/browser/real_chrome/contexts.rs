use std::path::{Path, PathBuf};
use std::time::Duration;

use browser::{TABS_AT_ONCE, Tab};
use fetching::serving::{Reply, Server, serve};
use serde_json::json;

use super::chrome::{Chrome, LIMIT, files_holding, run, visit};

const PAGE: &str = "<!doctype html><title>A page</title>";
const LOG_LINES_SAID: usize = 20;

fn site() -> Server {
    serve(vec![("set".to_string(), vec![Reply::page(PAGE)]), ("read".to_string(), vec![Reply::page(PAGE)])]).unwrap()
}

/// The `Cookie` header the site was sent with the request for `target`, such as `/read?ours`.
fn cookie_sent_for(site: &Server, target: &str) -> Option<String> {
    let request = site.requests().into_iter().find(|request| request.starts_with(&format!("GET {target} "))).unwrap();
    request.lines().find_map(|line| line.strip_prefix("Cookie: ")).map(str::to_string)
}

/// What tells a download that was slow from one that never began: how often the site was asked for it, what its folder
/// holds, and the end of what Chrome logged.
fn left_of_a_download(site: &Server, folder: &Path, log: &Path) -> String {
    let asked = site.asked().iter().filter(|asked| *asked == "download").count();
    let held = match std::fs::read_dir(folder) {
        Ok(entries) => format!("{:?}", entries.flatten().map(|entry| size_of(&entry.path())).collect::<Vec<_>>()),
        Err(error) => error.to_string(),
    };
    let logged = String::from_utf8_lossy(&std::fs::read(log).unwrap_or_default()).into_owned();
    let lines: Vec<&str> = logged.lines().collect();
    let ended = lines[lines.len().saturating_sub(LOG_LINES_SAID)..].join("\n");
    format!("the site was asked for it {asked} times, its folder held {held}, and Chrome's log ended:\n{ended}")
}

fn size_of(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    match file.metadata() {
        Ok(found) => format!("{name} of {} bytes", found.len()),
        Err(error) => format!("{name}: {error}"),
    }
}

/// Two chats' tabs in one workspace's context, as the hub opens them, and one in another workspace's.
#[tokio::test(flavor = "multi_thread")]
async fn a_cookie_set_in_one_tab_is_sent_from_another_in_its_context_and_from_none_in_another() {
    let site = site();
    let chrome = Chrome::start().await;
    let (ours, theirs) = (chrome.contexts.open().await.unwrap(), chrome.contexts.open().await.unwrap());
    let setting = chrome.contexts.open_tab(&ours).await.unwrap();
    visit(&setting, &format!("{}/set", site.base)).await;
    run(&setting, "document.cookie = 'kept=in-ours; max-age=3600'").await.unwrap();

    let (beside, elsewhere) =
        (chrome.contexts.open_tab(&ours).await.unwrap(), chrome.contexts.open_tab(&theirs).await.unwrap());
    visit(&beside, &format!("{}/read?ours", site.base)).await;
    visit(&elsewhere, &format!("{}/read?theirs", site.base)).await;
    let listed = (chrome.contexts.tabs(&ours), chrome.contexts.tabs(&theirs));
    chrome.stop().await;

    assert_eq!(cookie_sent_for(&site, "/read?ours").as_deref(), Some("kept=in-ours"));
    assert_eq!(cookie_sent_for(&site, "/read?theirs"), None);
    assert_eq!(listed, (vec![setting, beside], vec![elsewhere]));
}

/// Chrome writes the default context's cookies to `Default/Network/Cookies` within about 30 seconds, and never
/// those of a context it was asked for, as `docs/reference/chrome.md` says.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_context_leaves_nothing_on_disk_that_names_its_cookie_and_one_opened_after_has_none() {
    let site = site();
    let chrome = Chrome::start().await;
    let first = chrome.contexts.open().await.unwrap();
    let tab = chrome.contexts.open_tab(&first).await.unwrap();
    visit(&tab, &format!("{}/set", site.base)).await;
    let keeping = "document.cookie = 'roundhouse_kept_cookie=1; max-age=3600'; localStorage.roundhouse_kept_item = 1";
    run(&tab, keeping).await.unwrap();

    chrome.contexts.close(&first).await.unwrap();
    let left = [
        files_holding(&chrome.profile(), "roundhouse_kept_cookie"),
        files_holding(&chrome.profile(), "roundhouse_kept_item"),
    ];
    let _after = chrome.tab_at(&format!("{}/read?after", site.base)).await;
    let closed_tab_answers = tab.send("Runtime.evaluate", json!({ "expression": "1" }), LIMIT).await;
    let listed = chrome.contexts.tabs(&first);
    chrome.stop().await;

    assert_eq!(left, [Vec::<PathBuf>::new(), Vec::new()]);
    assert_eq!(cookie_sent_for(&site, "/read?after"), None);
    assert!(closed_tab_answers.is_err(), "{closed_tab_answers:?}");
    assert_eq!(listed, Vec::<Tab>::new());
}

/// A page opens a tab with each click that asks for one, `noopener` or not.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_opens_tabs_in_its_own_context_up_to_the_limit_and_one_past_it_never_loads() {
    let site =
        serve(vec![("opener".to_string(), vec![Reply::page(PAGE)]), ("opened".to_string(), vec![Reply::page(PAGE)])])
            .unwrap();
    let chrome = Chrome::start().await;
    let other = chrome.contexts.open().await.unwrap();
    let elsewhere = chrome.contexts.open_tab(&other).await.unwrap();
    let opener = chrome.tab_at(&format!("{}/opener", site.base)).await;

    for opening in 0..TABS_AT_ONCE + 2 {
        let noopener = if opening % 2 == 0 { "noopener" } else { "" };
        run(&opener, &format!("window.open('/opened?{opening}', '_blank', '{noopener}'); 1")).await.unwrap();
    }
    let full = || chrome.contexts.tabs(opener.context()).len() == TABS_AT_ONCE;
    waiting::task::until(LIMIT, "the page's tabs never filled its context", full).await;
    // As long as a tab within the limit takes to load, for one past it.
    let loaded = || site.asked().iter().filter(|asked| *asked == "opened").count() >= TABS_AT_ONCE - 1;
    waiting::task::until(LIMIT, "the page's tabs never loaded", loaded).await;
    waiting::task::for_what_mustnt_happen(Duration::from_millis(500)).await;
    let (tabs, others) = (chrome.contexts.tabs(opener.context()), chrome.contexts.tabs(&other));
    let loads = site.asked().iter().filter(|asked| *asked == "opened").count();
    chrome.stop().await;

    let by_page: Vec<_> = tabs.iter().map(Tab::opened_by_page).collect();
    assert_eq!(by_page, [vec![false], vec![true; TABS_AT_ONCE - 1]].concat());
    assert_eq!(loads, TABS_AT_ONCE - 1, "a tab past the limit loaded");
    assert_eq!(others, [elsewhere]);
}

/// A page's download is a real one, as one into a folder a test allows shows, which the hub never allows.
#[tokio::test(flavor = "multi_thread")]
async fn a_download_a_page_starts_writes_no_file() {
    let page = r#"<!doctype html><a id="get" href="/download" download="roundhouse-download.bin">Get it</a>"#;
    let body = "roundhouse downloaded bytes";
    let site =
        serve(vec![("page".to_string(), vec![Reply::page(page)]), ("download".to_string(), vec![Reply::file(body)])])
            .unwrap();
    let chrome = Chrome::start().await;
    let refusing = chrome.tab_at(&format!("{}/page", site.base)).await;
    let allowing = chrome.tab_at(&format!("{}/page", site.base)).await;
    let allowed = chrome.dir.path().join("allowed");
    let allow = json!({ "behavior": "allow", "downloadPath": allowed, "browserContextId": allowing.context() });
    chrome.browser.client().send_for_a_test("Browser.setDownloadBehavior", allow, None, LIMIT).await.unwrap();

    run(&refusing, "document.getElementById('get').click()").await.unwrap();
    let asked = || site.asked().iter().filter(|asked| *asked == "download").count() == 1;
    waiting::task::until(LIMIT, "the page didn't start its download", asked).await;
    run(&allowing, "document.getElementById('get').click()").await.unwrap();
    let written = allowed.join("roundhouse-download.bin");
    // The file is there before its bytes are, which are still in a `.crdownload` beside it until the download ends.
    let done = || std::fs::read_to_string(&written).is_ok_and(|read| read == body);
    let was_written = waiting::task::up_to(LIMIT, done).await;
    assert!(was_written, "the allowed download wasn't written: {}", left_of_a_download(&site, &allowed, &chrome.log()));
    let holding = files_holding(chrome.dir.path(), body);
    chrome.stop().await;

    assert_eq!(holding, [written]);
}

/// Chrome's crash handlers write `settings.dat` in their folder as they start. Only a Mac's are known to be told the
/// folder in the profile, as `docs/reference/chrome.md` says: Linux's and Windows' weren't tried. Stopping finds the
/// profile removed, with what the handlers wrote, and no process left that names it, which they do.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn chromes_crash_reports_are_kept_in_its_profile_and_go_with_it() {
    let chrome = Chrome::start().await;

    let settings = chrome.profile().join("Crashpad/settings.dat");
    waiting::task::until(LIMIT, "the crash handlers kept nothing in the profile", || settings.is_file()).await;
    chrome.stop().await;
}

/// Ending Chrome signals its process group, which reaches its helpers, but nothing does once Chrome has gone by itself,
/// as by crashing, since what led the group is gone. Its helpers go with it. Unix's alone, since on Windows `process`
/// can't ask whether a group still runs.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn chromes_helpers_go_once_chrome_alone_is_killed() {
    let site = site();
    let chrome = Chrome::start().await;
    chrome.tab_showing(&format!("{}/set", site.base)).await;
    let group = chrome.browser.id();
    let with_helpers = in_group(group);

    let killed = std::process::Command::new("kill").args(["-KILL", &group.to_string()]).status().unwrap();
    let gone = waiting::task::up_to(Duration::from_secs(3), || !process::group_running(group)).await;
    let left = in_group(group);
    process::signal_group(group, process::Signal::Kill);
    chrome.stop().await;

    assert!(with_helpers > 1, "Chrome had no helpers: {with_helpers} in its group");
    assert!(killed.success());
    assert!(gone, "{left} of Chrome's group still ran");
}

/// The processes in `group`, which leads it, as `ps` lists them.
#[cfg(unix)]
fn in_group(group: u32) -> usize {
    let listed = std::process::Command::new("ps").args(["-ax", "-o", "pgid="]).output().unwrap();
    String::from_utf8_lossy(&listed.stdout).lines().filter(|pgid| pgid.trim() == group.to_string()).count()
}
