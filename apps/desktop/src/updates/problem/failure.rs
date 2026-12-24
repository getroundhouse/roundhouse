use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fetching::FetchError;
use gpui_kit::{Global, Task};

use super::super::Download;
use super::super::answer::Answer;
use super::super::source::SourceError;

/// A laptop is often offline for an hour or two, which says nothing about updating.
const QUIET_FOR: Duration = Duration::from_hours(24);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Check,
    Download,
    Install,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The update server couldn't be reached, or didn't send the file, for longer than [`QUIET_FOR`].
    Unreachable,
    /// The feed or a package wasn't what the release workflow signed, so nothing from it was used.
    Refused(Refusal),
    Failed(Step),
    /// macOS runs the app from a read-only copy, because it was opened where it was downloaded.
    Translocated,
    ReadOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The update feed's signature doesn't match it.
    Unsigned,
    TooLong,
    NotAsListed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub kind: Kind,
    pub detail: String,
}

impl Problem {
    pub fn summary(&self) -> String {
        let refused = |what: &str| format!("Update refused: {what}");
        match self.kind {
            Kind::Unreachable => "Couldn't reach the update server".to_string(),
            Kind::Refused(Refusal::Unsigned) => refused("the update feed's signature doesn't match"),
            Kind::Refused(Refusal::TooLong) => refused("a download is longer than it should be"),
            Kind::Refused(Refusal::NotAsListed) => refused("a download doesn't match the update feed"),
            Kind::Failed(Step::Check) => "Couldn't check for updates".to_string(),
            Kind::Failed(Step::Download) => "Couldn't download an update".to_string(),
            Kind::Failed(Step::Install) => "Couldn't install the update".to_string(),
            Kind::Translocated => "Move Roundhouse to Applications to update it".to_string(),
            Kind::ReadOnly => "Can't update Roundhouse where it is".to_string(),
        }
    }
}

/// The source's own errors come back from Velopack whole.
pub(in super::super) fn problem(step: Step, error: &velopack::Error) -> Problem {
    let source = match error {
        velopack::Error::Io(io) => io.get_ref().and_then(|inner| inner.downcast_ref::<SourceError>()),
        _ => None,
    };
    let kind = match (source, error) {
        (
            Some(SourceError::Fetch(
                FetchError::Request { .. }
                | FetchError::Status { .. }
                | FetchError::Read { .. }
                | FetchError::CutShort { .. },
            )),
            _,
        )
        | (None, velopack::Error::Network(_)) => Kind::Unreachable,
        (Some(SourceError::Unsigned(_)), _) => Kind::Refused(Refusal::Unsigned),
        (Some(SourceError::Fetch(FetchError::TooLong { .. })), _) => Kind::Refused(Refusal::TooLong),
        (None, velopack::Error::ChecksumInvalid(..) | velopack::Error::SizeInvalid(..)) => {
            Kind::Refused(Refusal::NotAsListed)
        }
        (
            Some(SourceError::Unexpected(_) | SourceError::Unreadable(_) | SourceError::Fetch(FetchError::Save { .. }))
            | None,
            _,
        ) => Kind::Failed(step),
    };
    Problem { kind, detail: source.map_or_else(|| error.to_string(), ToString::to_string) }
}

#[derive(Default)]
pub(in super::super) struct Shown {
    pub(in super::super) problem: Option<Problem>,
    /// Only a check someone asked for needs an answer, even when a background download is visible.
    pub(in super::super) checking: bool,
    pub(in super::super) download: Option<Download>,
    pub(in super::super) ready: Option<String>,
    pub(in super::super) nothing_newer: bool,
    pub(in super::super) ahead_of_stable: bool,
    pub(in super::super) checked_at: Option<SystemTime>,
    pub(in super::super) answer: Option<Answer>,
    /// Replacing the answer cancels its timer, so it can't clear a later answer.
    pub(in super::super) clear_answer: Option<Task<()>>,
}

impl Global for Shown {}

/// A downloaded update says it as its card instead, over the version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Said<'a> {
    Checking,
    Download(Download),
    Answer(Answer),
    Problem(&'a Problem),
}

impl Shown {
    /// Checking again during a download leaves its progress in place. Both hide any earlier problem.
    pub(in super::super) fn said(&self) -> Option<Said<'_>> {
        if let Some(download) = self.download {
            Some(Said::Download(download))
        } else if self.checking {
            Some(Said::Checking)
        } else if let Some(answer) = self.answer {
            Some(Said::Answer(answer))
        } else {
            self.problem.as_ref().map(Said::Problem)
        }
    }

    /// Being out of reach only shows once it has lasted, unless someone checked, and anything else at once.
    pub(in super::super) fn record(&mut self, outcome: Result<(), Problem>, out_of_reach: Duration) {
        self.download = None;
        let asked = std::mem::take(&mut self.checking);
        match outcome {
            Ok(()) => self.problem = None,
            Err(problem) if problem.kind == Kind::Unreachable && out_of_reach < QUIET_FOR && !asked => {}
            Err(problem) => self.problem = Some(problem),
        }
    }
}

/// Kept in a file, so it counts across restarts, and in the time on the clock, which goes on while the Mac sleeps.
pub(in super::super) struct OutOfReach {
    pub(super) file: PathBuf,
}

impl OutOfReach {
    pub(in super::super) fn in_dir(dir: &Path) -> Self {
        Self { file: dir.join("update-server-out-of-reach-since") }
    }

    pub(in super::super) fn note(&self, reached: bool, now: SystemTime) -> Duration {
        if reached {
            // Most looks reach it, so there's usually nothing to remove.
            let _ = std::fs::remove_file(&self.file);
            return Duration::ZERO;
        }
        if let Some(since) = self.since() {
            // A clock set back counts as no time.
            return now.duration_since(since).unwrap_or_default();
        }
        // If this can't be saved, such as before the hub has made the directory, the next look starts the count.
        let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let _ = std::fs::write(&self.file, seconds.to_string());
        Duration::ZERO
    }

    pub(super) fn since(&self) -> Option<SystemTime> {
        let seconds = std::fs::read_to_string(&self.file).ok()?.trim().parse().ok()?;
        Some(UNIX_EPOCH + Duration::from_secs(seconds))
    }
}
