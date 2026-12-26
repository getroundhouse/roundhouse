//! The real browser, started as the hub starts it, and what the tests ask of its tabs.

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use browser::testing::builds_for_tests;
use browser::{Browser, Contexts, Openable, Reading, Tab};
use process::testing::is_running;
use serde_json::{Value, json};

pub(super) const LIMIT: Duration = waiting::LIMIT;
/// As the hub reads a page.
pub(super) const READ: Reading = Reading { longest_address: 100 };

/// Chrome, its contexts followed, with its profile in a folder of the test's.
pub(super) struct Chrome {
    pub(super) browser: Browser,
    pub(super) contexts: Contexts,
    pub(super) dir: tempfile::TempDir,
}

impl Chrome {
    pub(super) async fn start() -> Self {
        let builds = builds_for_tests().unwrap();
        let ensuring = builds.clone();
        tokio::task::spawn_blocking(move || ensuring.ensure()).await.unwrap().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("profile");
        let (browser, events) = Browser::start(&builds, &profile, &dir.path().join("browser.log")).await.unwrap();
        let contexts = Contexts::follow(browser.client(), events).await.unwrap();
        Self { browser, contexts, dir }
    }

    pub(super) fn profile(&self) -> PathBuf {
        self.dir.path().join("profile")
    }

    /// A new tab already shows `about:blank`. Leave the first navigation to the test.
    pub(super) async fn blank_tab(&self) -> Tab {
        let context = self.contexts.open().await.unwrap();
        self.contexts.open_tab(&context).await.unwrap()
    }

    /// A tab in a new context whose page at `url` has loaded, as [`show`] waits for it.
    pub(super) async fn tab_showing(&self, url: &str) -> Tab {
        let tab = self.blank_tab().await;
        show(&tab, url).await;
        tab
    }

    /// Windows can keep Chrome's databases locked until it exits. Read those before `stop` removes the profile.
    pub(super) async fn stop_and_finish<const N: usize>(mut self, searches: [Search<'_>; N]) -> [Vec<PathBuf>; N] {
        if searches.iter().any(|search| !search.locked.is_empty()) {
            self.browser.client().send("Browser.close", json!({}), None, LIMIT).await.unwrap();
            waiting::task::for_signal("Chrome did not exit after Browser.close", self.browser.exited()).await;
        }
        let found = searches.map(Search::finish);
        self.stop().await;
        found
    }

    /// Stops it, and finds none of its processes left, nor its profile.
    pub(super) async fn stop(self) {
        let Self { browser, dir, .. } = self;
        let (id, profile) = (browser.id(), dir.path().join("profile"));
        browser.stop().await;
        // Chrome's helpers can go a moment after it.
        let gone = || !is_running(id) && helpers_left(&profile).is_empty();
        waiting::task::wait("Chrome's processes are still running", gone).await;
        assert!(!profile.exists());
    }
}

/// An address the test serves, as [`Tab::navigate`] takes it.
pub(super) fn openable(address: &str) -> Openable {
    Openable::parse(address).unwrap()
}

/// Opens `url` in the tab, and returns once its page has loaded. [`Tab::navigate`] then waits for the page's network
/// to go quiet, which Chrome says about a second after a load, so a test that isn't about that opens its page here.
pub(super) async fn show(tab: &Tab, url: &str) {
    let mut events = tab.events();
    let navigated = tab.send("Page.navigate", json!({ "url": url }), LIMIT).await.unwrap();
    assert_eq!(navigated.get("errorText"), None, "{url}: {navigated}");
    // Chrome can answer the script below before the tab has heard which document to number elements on.
    // A navigation within the same document has no new loader.
    if let Some(loader) = navigated["loaderId"].as_str() {
        waiting::task::wait(format!("the tab never saw the navigation to {url}"), || {
            std::iter::from_fn(|| events.try_recv().ok())
                .any(|event| event.method == "Page.frameNavigated" && event.params["frame"]["loaderId"] == loader)
        })
        .await;
    }
    waiting::task::wait_ok_async(|| async {
        let at = run(tab, "document.readyState + ' ' + location.href").await?;
        if at == format!("complete {url}") { Ok(()) } else { Err(format!("{url} hasn't loaded: {at}")) }
    })
    .await;
}

/// What `expression` comes to in the tab's page, with the user's gesture, as a click would give it.
pub(super) async fn run(tab: &Tab, expression: &str) -> Result<Value, String> {
    let evaluate = json!({ "expression": expression, "returnByValue": true, "userGesture": true });
    let evaluated = tab.send("Runtime.evaluate", evaluate, LIMIT).await.map_err(|e| e.to_string())?;
    match evaluated.get("exceptionDetails") {
        Some(thrown) => Err(thrown.to_string()),
        None => Ok(evaluated["result"]["value"].clone()),
    }
}

/// The helpers of the browser with this profile still running, which are told its folder. Other tests' browsers run
/// from the same build at the same time, so it's by the profile, not by the build's folder.
#[cfg(unix)]
fn helpers_left(profile: &Path) -> Vec<String> {
    let listed = std::process::Command::new("ps").args(["-ax", "-o", "command="]).output().unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout);
    listed.lines().filter(|command| command.contains(profile.to_str().unwrap())).map(str::to_string).collect()
}

/// No program's arguments are read here, and Windows removes the profile only once no helper has it open, which
/// [`Chrome::stop`] finds.
#[cfg(windows)]
fn helpers_left(_profile: &Path) -> Vec<String> {
    Vec::new()
}

/// Search while Chrome is running. [`Chrome::stop_and_finish`] reads any files Windows has locked.
pub(super) fn files_holding<'a>(dir: &Path, text: &'a str) -> Search<'a> {
    let mut search = Search { root: dir.to_path_buf(), text: text.as_bytes(), found: Vec::new(), locked: Vec::new() };
    search.visit(dir).unwrap_or_else(|e| panic!("Couldn't search {dir:?}: {e}"));
    assert!(dir.is_dir(), "Lost the directory being searched: {dir:?}");
    search
}

pub(super) struct Search<'a> {
    root: PathBuf,
    text: &'a [u8],
    found: Vec<PathBuf>,
    locked: Vec<PathBuf>,
}

impl Search<'_> {
    fn visit(&mut self, path: &Path) -> io::Result<()> {
        let metadata = path.metadata()?;
        if metadata.is_dir() {
            for entry in fs::read_dir(path)? {
                let child = entry.unwrap().path();
                // Chrome can remove an entry between listing the directory and opening the entry.
                match self.visit(&child) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => panic!("Couldn't search {child:?}: {e}"),
                }
            }
        } else if metadata.is_file() {
            match self.read(path) {
                // ERROR_ACCESS_DENIED, as for a file being removed that Chrome still has open, ERROR_SHARING_VIOLATION
                // or ERROR_LOCK_VIOLATION.
                Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                    self.locked.push(path.to_path_buf());
                }
                read => read?,
            }
        }
        Ok(())
    }

    fn read(&mut self, path: &Path) -> io::Result<()> {
        if fs::read(path)?.windows(self.text.len()).any(|at| at == self.text) {
            self.found.push(path.to_path_buf());
        }
        Ok(())
    }

    fn finish(mut self) -> Vec<PathBuf> {
        for path in std::mem::take(&mut self.locked) {
            match self.read(&path) {
                Ok(()) => {}
                // Chrome removes temporary files as it closes.
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => panic!("Couldn't read {path:?} after Chrome exited: {e}"),
            }
        }
        assert!(self.root.is_dir(), "Lost the directory being searched: {:?}", self.root);
        self.found
    }
}
