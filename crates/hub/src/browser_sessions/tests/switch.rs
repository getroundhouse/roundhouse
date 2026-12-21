//! Turning the hub's browser on and off, with a stand-in for Chrome, or a listing and an archive the test serves in
//! place of Google's. Time is moved on tokio's clock, paused only while it's moved.

use std::path::Path;
use std::time::Duration;

use browser::testing::{Archive, listing};
use browser::{Builds, Platform, Source};
use fetching::serving::{Reply, Server, serve};

use super::browser::{chat_tab, later};
use super::stand_in::{A_DAY, sessions, stopped, turned_on, with_a_stand_in};
use crate::browser_sessions::{BrowserError, BrowserSessions, Closed, HubChrome};

const STABLE: &str = "158.0.8127.107";
const NEXT: &str = "159.0.8200.12";
const LATER: &str = "160.0.8300.5";

/// Google's listing, which names each of `stables` in turn as Stable, then the last from then on, where `None` is a
/// listing cut off on its way, and the archive, served by a second server, since the listing names its address.
struct Google {
    listing: Server,
    archives: Server,
}

fn google(stables: &[Option<&str>]) -> Google {
    let platform = Platform::of_this_machine().unwrap();
    let archive = Archive::build(platform, b"the program").unwrap();
    let archives = serve(vec![("chrome.zip".to_string(), vec![Reply::file(archive)])]).unwrap();
    let url = format!("{}/chrome.zip", archives.base);
    let listed = |stable: Option<&str>| match stable {
        Some(version) => Reply::file(listing(version.parse().unwrap(), platform, &url)),
        None => Reply::cut_off(b"{".to_vec(), 1000),
    };
    Google {
        listing: serve(vec![("listing.json".to_string(), stables.iter().copied().map(listed).collect())]).unwrap(),
        archives,
    }
}

/// The versions in the hub's builds folder, newest first.
fn installed(dir: &Path) -> Vec<String> {
    let source = Source { listing: String::new(), platform: Platform::of_this_machine().unwrap() };
    let builds = Builds::new(dir.join("browser/builds"), source).installed().unwrap();
    builds.iter().map(|build| build.version().to_string()).collect()
}

/// With a build there, a session that opened would start it, which the stand-in would record. With none, it would
/// download one first.
#[tokio::test]
async fn while_off_a_chat_is_refused_its_tab_and_nothing_is_started_downloaded_or_asked_of_google() {
    for (case, with_a_build) in [("with a build", true), ("with none", false)] {
        let google = google(&[Some(STABLE)]);
        let dir = tempfile::tempdir().unwrap();
        let record = with_a_build.then(|| with_a_stand_in(dir.path()));
        let sessions = sessions(dir.path(), &google.listing.base);

        let refused = sessions.chat_tab(&"w".into(), &"a".into()).await;
        later(A_DAY * 2).await;
        tokio::task::yield_now().await;

        assert!(matches!(refused, Err(BrowserError::Off)), "{case}: {refused:?}");
        assert!(!sessions.is_looking(), "{case}: look task started while off");
        assert_eq!(sessions.looks_started(), 0, "{case}: look task started while off");
        let started = record.map_or_default(|record| record.lines());
        assert_eq!(started, Vec::<serde_json::Value>::new(), "{case}: Chrome was started");
        assert_eq!(google.listing.asked(), Vec::<String>::new(), "{case}");
        assert_eq!(dir.path().join("browser").exists(), with_a_build, "{case}: only the stand-in is there");
        assert!(!sessions.browser_runs(), "{case}");
    }
}

/// So an agent's first call doesn't wait for it. Turning it on is the setting changing, which waits for nothing.
#[tokio::test]
async fn turned_on_it_downloads_stables_build_at_once_and_turned_on_again_asks_nothing_more() {
    let google = google(&[Some(STABLE)]);
    let dir = tempfile::tempdir().unwrap();
    let sessions = sessions(dir.path(), &google.listing.base);

    sessions.turn(true);
    waiting::task::wait("Stable's build to download", || {
        installed(dir.path()) == [STABLE] && sessions.looks_completed() == 1
    })
    .await;
    sessions.turn(true);
    tokio::task::yield_now().await;
    let running = sessions.browser_runs();
    let started = sessions.looks_started();
    let ticks = sessions.looks_ticks();
    sessions.stop().await;

    assert_eq!((started, ticks), (1, 1), "turning on again started another look");
    assert_eq!(google.listing.asked(), ["listing.json"]);
    assert_eq!(google.archives.asked(), ["chrome.zip"]);
    assert!(!running, "a download starts no browser");
}

/// *Unconfirmed:* once a day, and carrying on with the build it has.
#[tokio::test]
async fn while_on_it_looks_for_a_newer_stable_build_each_day_and_carries_on_when_the_listing_cant_be_read() {
    let google = google(&[Some(STABLE), None, Some(NEXT)]);
    let dir = tempfile::tempdir().unwrap();
    let sessions = sessions(dir.path(), &google.listing.base);
    sessions.turn(true);
    waiting::task::wait("Stable's build to download", || {
        installed(dir.path()) == [STABLE] && sessions.looks_completed() == 1
    })
    .await;

    // An hour short, so the real time the first look took can't bring the second one into it.
    later(A_DAY.saturating_sub(Duration::from_hours(1))).await;
    tokio::task::yield_now().await;
    let before_a_day = (google.listing.asked().len(), sessions.looks_ticks());
    later(Duration::from_hours(1)).await;
    waiting::task::wait("the second look to finish", || sessions.looks_completed() == 2).await;
    let unread = installed(dir.path());
    later(A_DAY).await;
    waiting::task::wait("the newer build to download", || {
        installed(dir.path()) == [NEXT, STABLE] && sessions.looks_completed() == 3
    })
    .await;
    sessions.turn(false);
    later(A_DAY * 2).await;
    tokio::task::yield_now().await;
    let looking_after_off = sessions.is_looking();
    let ticks_after_off = sessions.looks_ticks();
    sessions.stop().await;

    assert_eq!(before_a_day, (1, 1), "it looked again within a day");
    assert_eq!(unread, [STABLE], "a listing it couldn't read changed nothing");
    assert!(!looking_after_off, "look task stayed alive once turned off");
    assert_eq!(ticks_after_off, 3, "it ticked again once it was off");
    assert_eq!(google.listing.asked().len(), 3, "it looked again once it was off");
    assert_eq!(google.archives.asked(), ["chrome.zip", "chrome.zip"]);
}

/// A hub that never starts its browser would otherwise keep every build it downloaded, since only a start removed
/// any. A browser that runs may run the oldest, so its builds stay until the next start.
#[tokio::test]
async fn a_newer_build_downloaded_leaves_only_it_and_the_one_before_unless_a_browser_runs() {
    let mut kept = Vec::new();
    for runs in [false, true] {
        let google = google(&[Some(STABLE), Some(NEXT), Some(LATER)]);
        let dir = tempfile::tempdir().unwrap();
        // The stand-in says it's Stable's build, so the first look downloads nothing where it's there.
        let record = runs.then(|| with_a_stand_in(dir.path()));
        let every = Duration::from_mins(10);
        let source = Source {
            listing: format!("{}/listing.json", google.listing.base),
            platform: Platform::of_this_machine().unwrap(),
        };
        let sessions = BrowserSessions::new(Some(HubChrome { dir: dir.path().join("browser"), source }), every);
        sessions.turn(true);
        waiting::task::wait("the first look", || installed(dir.path()) == [STABLE] && sessions.looks_completed() == 1)
            .await;
        if runs {
            chat_tab(&sessions, "w", "a").await;
        }

        later(every).await;
        waiting::task::wait("the next build to download", || {
            installed(dir.path()).len() == 2 && sessions.looks_completed() == 2
        })
        .await;
        let with_two = installed(dir.path());
        later(every).await;
        // Removing older builds runs before `looks_completed` advances.
        waiting::task::wait("the third look to finish", || sessions.looks_completed() == 3).await;
        let all = [LATER, NEXT, STABLE].map(str::to_string);
        let running = sessions.browser_runs();
        kept.push((runs, running, with_two, installed(dir.path()), all));
        sessions.stop().await;
        drop(record);
    }

    for (runs, running, with_two, left, all) in kept {
        assert_eq!(running, runs);
        assert_eq!(with_two, [NEXT, STABLE], "the one before is kept to go back to");
        if runs {
            assert_eq!(left, all, "a browser that runs keeps the build it runs");
        } else {
            assert_eq!(left, [LATER, NEXT]);
        }
    }
}

#[tokio::test]
async fn turning_it_off_closes_every_session_and_stops_the_browser_and_each_chat_is_told_once_it_is_on_again() {
    let dir = tempfile::tempdir().unwrap();
    let record = with_a_stand_in(dir.path());
    let sessions = turned_on(dir.path());
    let (a, elsewhere) = (chat_tab(&sessions, "w", "a").await, chat_tab(&sessions, "v", "a").await);
    let browser = record.browsers()[0];

    sessions.turn(false);
    stopped(browser).await;
    let refused = sessions.chat_tab(&"w".into(), &"a".into()).await;
    let tabs = sessions.tabs(&"w".into());
    sessions.turn(true);
    let (a_again, elsewhere_again) = (chat_tab(&sessions, "w", "a").await, chat_tab(&sessions, "v", "a").await);
    let told_again = chat_tab(&sessions, "w", "a").await.closed_before;
    let browsers = record.browsers().len();
    sessions.stop().await;

    assert!(matches!(refused, Err(BrowserError::Off)), "{refused:?}");
    assert!(tabs.is_empty());
    let told = (a_again.closed_before, elsewhere_again.closed_before, told_again);
    assert_eq!(told, (Some(Closed::TurnedOff), Some(Closed::TurnedOff), None));
    assert_ne!(a_again.tab.context(), a.tab.context());
    assert_ne!(elsewhere_again.tab.context(), elsewhere.tab.context());
    assert_eq!(browsers, 2, "turned on again, the next session started another");
}
