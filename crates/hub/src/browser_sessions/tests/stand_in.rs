//! A stand-in for Chrome as a hub's one build, which keeps contexts and tabs as Chrome does and says what it was asked.

use std::path::{Path, PathBuf};
use std::time::Duration;

use browser::{ContextId, Platform, Source};
use process::testing::{Example, install_program, is_running};
use serde_json::Value;

use crate::browser_sessions::BrowserSessions;

static STAND_IN: Example = Example::new("chrome_standin");

pub(crate) const LIMIT: Duration = Duration::from_secs(10);
pub(crate) const A_DAY: Duration = Duration::from_hours(24);

/// The sessions in `dir`'s browser folder, with builds listed at `listing`, a server's address.
pub(crate) fn sessions(dir: &Path, listing: &str) -> BrowserSessions {
    let source = Source { listing: format!("{listing}/listing.json"), platform: Platform::of_this_machine().unwrap() };
    BrowserSessions::new(dir.join("browser"), Some(source), A_DAY)
}

/// The sessions in `dir`'s browser folder, turned on, with a listing nobody serves.
pub(crate) fn turned_on(dir: &Path) -> BrowserSessions {
    let sessions = sessions(dir, fetching::serving::NOWHERE);
    sessions.turn(true);
    sessions
}

/// A hub's browser folder, with the stand-in as its one build, beside what it was asked.
pub(crate) fn with_a_stand_in(dir: &Path) -> Record {
    let platform = browser::Platform::of_this_machine().unwrap();
    let program = dir.join("browser/builds/158.0.8127.107").join(platform.program());
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    install_program(&STAND_IN.path(), &program).unwrap();
    Record(program.with_file_name("standin-record.jsonl"))
}

/// What the stand-in was started with and asked, a line each.
pub(crate) struct Record(PathBuf);

impl Record {
    pub(crate) fn lines(&self) -> Vec<Value> {
        let read = std::fs::read_to_string(&self.0).unwrap_or_default();
        read.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    /// The process of each start, after the first, which only asks the build its user agent.
    pub(crate) fn browsers(&self) -> Vec<u32> {
        let pids = self.lines().iter().filter_map(|line| line["pid"].as_u64()).collect::<Vec<_>>();
        pids.into_iter().skip(1).map(|pid| u32::try_from(pid).unwrap()).collect()
    }

    /// The contexts it was asked to close, in turn.
    pub(crate) fn closed(&self) -> Vec<ContextId> {
        let disposed = |line: &Value| line["method"] == "Target.disposeBrowserContext";
        let lines = self.lines().into_iter().filter(disposed);
        lines.map(|line| serde_json::from_value(line["params"]["browserContextId"].clone()).unwrap()).collect()
    }
}

pub(crate) async fn stopped(id: u32) {
    waiting::task::until(LIMIT, "the browser is still running", || !is_running(id)).await;
}
