use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use browser::testing::listing;
use browser::{Browser, Builds, CommandError, Platform, Source, StartError, Updated, Version};
use fetching::serving::{NOWHERE, Reply, serve};
use process::testing::{Example, install_program, is_running, write_program};
use serde_json::{Value, json};

static STAND_IN: Example = Example::new("chrome_standin");

const OLDER: &str = "158.0.8127.107";
const NEWER: &str = "159.0.8200.12";
const LIMIT: Duration = Duration::from_secs(10);

/// A folder of builds, with the browser's profile and log beside it.
struct Hub {
    dir: tempfile::TempDir,
}

impl Hub {
    fn new() -> Self {
        Self { dir: tempfile::tempdir().unwrap() }
    }

    fn builds(&self) -> Builds {
        self.builds_from(NOWHERE)
    }

    fn builds_from(&self, listing: &str) -> Builds {
        Builds::new(self.dir.path().join("builds"), Source { listing: listing.to_string(), platform: platform() })
    }

    fn profile(&self) -> PathBuf {
        self.dir.path().join("profile")
    }

    async fn start(&self) -> Result<Browser, StartError> {
        let log = self.dir.path().join("browser.log");
        Browser::start(&self.builds(), &self.profile(), &log).await.map(|(browser, _events)| browser)
    }

    /// A build whose program is the stand-in, which writes beside itself what it's asked.
    fn with_stand_in(&self, version: &str) -> Record {
        let program = self.program(version);
        install_program(&STAND_IN.path(), &program).unwrap();
        Record(program.with_file_name("standin-record.jsonl"))
    }

    fn with_a_build_that_wont_start(&self, version: &str) {
        write_program(&self.program(version), "not a program").unwrap();
    }

    fn program(&self, version: &str) -> PathBuf {
        let program = self.dir.path().join("builds").join(version).join(platform().program());
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        program
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<_> =
            fs::read_dir(self.dir.path().join("builds")).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        names.sort();
        names.into_iter().map(|name| name.into_string().unwrap()).collect()
    }
}

/// What the stand-in was started with, and asked, a line each.
struct Record(PathBuf);

impl Record {
    fn lines(&self) -> Vec<Value> {
        let read = fs::read_to_string(&self.0).unwrap_or_default();
        read.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    fn starts(&self) -> Vec<Vec<String>> {
        let args =
            |line: &Value| Some(line["args"].as_array()?.iter().map(|arg| arg.as_str().unwrap().to_string()).collect());
        self.lines().iter().filter_map(args).collect()
    }

    fn asked(&self) -> Vec<String> {
        self.lines().iter().filter_map(|line| Some(line["method"].as_str()?.to_string())).collect()
    }
}

fn platform() -> Platform {
    Platform::of_this_machine().unwrap()
}

fn user_agent_given(start: &[String]) -> Option<&str> {
    start.iter().find_map(|arg| arg.strip_prefix("--user-agent="))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_builds_first_start_asks_its_user_agent_and_starts_it_with_headless_taken_out() {
    let hub = Hub::new();
    let record = hub.with_stand_in(OLDER);

    let browser = hub.start().await.unwrap();
    browser.stop().await;

    let starts = record.starts();
    assert_eq!(starts.len(), 2, "{starts:?}");
    assert_eq!(user_agent_given(&starts[0]), None, "the first asks the build what it sends");
    let expected = "Mozilla/5.0 (Stand-in) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36";
    assert_eq!(user_agent_given(&starts[1]), Some(expected));
    for switch in [
        "--headless=new",
        "--remote-debugging-pipe",
        "--disable-blink-features=AutomationControlled",
        "--window-size=1440,900",
        "--screen-info={1920x1080}",
        "--no-first-run",
        "--no-default-browser-check",
        "--use-mock-keychain",
        "--password-store=basic",
    ] {
        assert!(starts.iter().all(|start| start.iter().any(|arg| arg == switch)), "{switch} in {starts:?}");
    }
    let profiles: Vec<_> =
        starts.iter().map(|start| start.iter().find_map(|arg| arg.strip_prefix("--user-data-dir="))).collect();
    let profile = hub.profile().display().to_string();
    assert_eq!(profiles, [Some(format!("{profile}-asking").as_str()), Some(profile.as_str())]);
    let reports: Vec<_> = record.lines().iter().filter_map(|line| line["dumps"].as_str().map(PathBuf::from)).collect();
    let in_profile = [hub.dir.path().join("profile-asking/Crashpad"), hub.profile().join("Crashpad")];
    assert_eq!(reports, in_profile, "each start's crash reports are kept in its profile");
    assert!(!hub.dir.path().join("profile-asking").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_later_start_of_the_same_build_doesnt_ask_again() {
    let hub = Hub::new();
    let record = hub.with_stand_in(OLDER);
    hub.start().await.unwrap().stop().await;

    let browser = hub.start().await.unwrap();
    browser.stop().await;

    let starts = record.starts();
    assert_eq!(starts.len(), 3, "{starts:?}");
    assert_eq!(user_agent_given(&starts[2]), user_agent_given(&starts[1]));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_build_before_starts_when_the_newest_wont_and_the_newest_isnt_started_or_downloaded_again() {
    let hub = Hub::new();
    hub.with_stand_in(OLDER);
    hub.with_a_build_that_wont_start(NEWER);

    let browser = hub.start().await.unwrap();
    let started = browser.version();
    browser.stop().await;
    let archives = serve(vec![("chrome.zip".to_string(), vec![Reply::file(b"a build".to_vec())])]).unwrap();
    let newer: Version = NEWER.parse().unwrap();
    let listed = listing(newer, platform(), &format!("{}/chrome.zip", archives.base));
    let google = serve(vec![("listing.json".to_string(), vec![Reply::file(listed)])]).unwrap();
    let builds = hub.builds_from(&format!("{}/listing.json", google.base));
    let updated = tokio::task::spawn_blocking(move || builds.update()).await.unwrap().unwrap();

    assert_eq!(started.to_string(), OLDER);
    assert_eq!(hub.names(), [".lock".to_string(), OLDER.to_string(), format!("{NEWER}.wont-start")]);
    assert_eq!(updated, Updated::PassedOver(newer));
    assert_eq!(archives.asked(), Vec::<String>::new());
}

/// Then it's likelier the machine than the builds, and a build marked would never be tried again.
#[tokio::test(flavor = "multi_thread")]
async fn when_no_build_starts_none_is_marked() {
    let hub = Hub::new();
    hub.with_a_build_that_wont_start(OLDER);
    hub.with_a_build_that_wont_start(NEWER);

    let started = hub.start().await;

    let tried: Vec<_> = match &started {
        Err(StartError::NoneStarted(tried)) => tried.iter().map(|(version, _)| version.to_string()).collect(),
        other => panic!("{:?}", other.as_ref().map(Browser::version)),
    };
    assert_eq!(tried, [NEWER, OLDER]);
    assert_eq!(hub.names(), [OLDER, NEWER]);
}

/// Any build would have failed the same, so marking one would lose a build that starts.
#[tokio::test(flavor = "multi_thread")]
async fn a_failure_in_the_hubs_own_folders_counts_against_no_build() {
    let hub = Hub::new();
    hub.with_stand_in(OLDER);
    hub.with_stand_in(NEWER);
    let log = hub.dir.path().join("a folder, not a log");
    fs::create_dir(&log).unwrap();

    let started = Browser::start(&hub.builds(), &hub.profile(), &log).await;

    assert!(
        matches!(&started, Err(StartError::Folder { path, .. }) if *path == log),
        "{:?}",
        started.as_ref().map(|(browser, _)| browser.version())
    );
    assert_eq!(hub.names(), [OLDER, NEWER]);
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_build_nothing_starts() {
    let hub = Hub::new();

    let started = hub.start().await;

    assert!(matches!(started, Err(StartError::NoBuild)), "{:?}", started.as_ref().map(Browser::version));
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_the_browser_closes_it_and_removes_its_profile() {
    let hub = Hub::new();
    let record = hub.with_stand_in(OLDER);
    let browser = hub.start().await.unwrap();
    let id = browser.id();

    browser.stop().await;

    assert!(!is_running(id));
    assert!(!hub.profile().exists());
    assert_eq!(record.asked().last().map(String::as_str), Some("Browser.close"));
}

/// As when a test that started it fails.
#[tokio::test(flavor = "multi_thread")]
async fn dropping_the_browser_ends_it() {
    let hub = Hub::new();
    hub.with_stand_in(OLDER);
    let browser = hub.start().await.unwrap();
    let id = browser.id();

    drop(browser);

    waiting::task::until(LIMIT, "the browser is still running", || !is_running(id)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn runtime_enable_never_reaches_the_browser() {
    let hub = Hub::new();
    let record = hub.with_stand_in(OLDER);
    let browser = hub.start().await.unwrap();

    let enabled = browser.client().send("Runtime.enable", json!({}), None, LIMIT).await;
    let evaluated = browser.client().send("Runtime.evaluate", json!({ "expression": "1" }), None, LIMIT).await;
    browser.stop().await;

    assert!(matches!(enabled, Err(CommandError::NeverSent { .. })), "{enabled:?}");
    assert!(matches!(evaluated, Err(CommandError::Refused { code: -32601, .. })), "{evaluated:?}");
    let asked = ["Browser.getVersion", "Browser.close", "Browser.getVersion", "Runtime.evaluate", "Browser.close"];
    assert_eq!(record.asked(), asked, "a first start, which asks the user agent, then the start the test used");
}
