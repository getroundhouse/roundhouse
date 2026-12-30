//! Empties the workspace so its files can be archived, whatever becomes of the connection that asked for it.

use std::future::ready;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::ApiError;
use protocol::worker::ArchiveScript;
use protocol::worker::archiving::{ArchiveProgress, ArchiveReached, ArchiveStep, Archiving};
use rrpc::{Context, Error, Feed, HandlerResult};
use tokio::sync::watch;
use tracing::warn;
use worker_execution::OpenExecutions;

use super::super::super::{State, scripts};
use super::super::service::Service;

impl Archiving for Service {
    fn progress(
        &self,
        _cx: Context,
    ) -> impl Future<Output = rrpc::Result<Feed<Option<ArchiveProgress>, Option<ArchiveProgress>>>> {
        ready(Ok(super::super::progress::follow(self.state.archive.progress.subscribe())))
    }

    fn prepare(&self, cx: Context, attempt: u64, step: ArchiveStep) -> impl Future<Output = HandlerResult<()>> {
        let emptying = Emptying { state: self.state.clone(), executions: self.executions.clone(), attempt };
        ready(emptying.ask(step).and_then(|()| cx.reply(())))
    }
}

/// How far the one attempt a worker takes has come.
pub(in crate::serve) struct Archive {
    pub(super) progress: watch::Sender<(u64, Option<ArchiveProgress>)>,
    asked: Mutex<Asked>,
}

#[derive(Default)]
struct Asked {
    attempt: Option<u64>,
    drain: Drain,
    script: Script,
    /// A task is doing what's been asked for.
    working: bool,
}

#[derive(Default, PartialEq, Eq)]
enum Drain {
    #[default]
    NotAsked,
    Wanted,
    UnderWay,
    Done,
}

#[derive(Default)]
enum Script {
    #[default]
    NotAsked,
    Wanted(Box<ArchiveScript>),
    /// It never runs again.
    Taken,
}

enum Next {
    Drain,
    Script(Box<ArchiveScript>),
}

impl Default for Archive {
    fn default() -> Self {
        Self { progress: watch::Sender::new((0, None)), asked: Mutex::default() }
    }
}

impl Archive {
    pub(in crate::serve) fn is_asked_for(&self) -> bool {
        self.asked.lock().attempt.is_some()
    }

    fn tell(&self, attempt: u64, reached: ArchiveReached) {
        let progress = Some(ArchiveProgress { attempt, reached });
        self.progress.send_modify(|current| *current = (current.0 + 1, progress));
    }
}

impl Asked {
    fn want(&mut self, step: ArchiveStep) {
        if matches!(step, ArchiveStep::Close) {
            return;
        }
        if self.drain == Drain::NotAsked {
            self.drain = Drain::Wanted;
        }
        if let ArchiveStep::Script(script) = step
            && matches!(self.script, Script::NotAsked)
        {
            self.script = Script::Wanted(script);
        }
    }

    fn next(&mut self) -> Option<Next> {
        if self.drain == Drain::Wanted {
            self.drain = Drain::UnderWay;
            return Some(Next::Drain);
        }
        if self.drain == Drain::Done && matches!(self.script, Script::Wanted(_)) {
            let Script::Wanted(script) = std::mem::replace(&mut self.script, Script::Taken) else { return None };
            return Some(Next::Script(script));
        }
        self.working = false;
        None
    }
}

pub(super) struct Emptying {
    pub(super) state: Arc<State>,
    pub(super) executions: Arc<OpenExecutions>,
    pub(super) attempt: u64,
}

impl Emptying {
    pub(super) fn ask(self, step: ArchiveStep) -> rrpc::Result<()> {
        let archive = &self.state.archive;
        let mut asked = archive.asked.lock();
        if *asked.attempt.get_or_insert(self.attempt) != self.attempt {
            return Err(Error::Conflict);
        }
        self.close();
        let failed = |progress: &ArchiveProgress| matches!(progress.reached, ArchiveReached::DrainFailed(_));
        // Whoever asks again after a failure mustn't take it for the answer.
        let again = !matches!(step, ArchiveStep::Close) && asked.drain == Drain::NotAsked;
        let told = archive.progress.borrow().1.clone();
        if told.as_ref().is_none_or(|told| again && failed(told)) {
            archive.tell(self.attempt, ArchiveReached::Closed);
        }
        asked.want(step);
        let works = asked.drain == Drain::Wanted || matches!(asked.script, Script::Wanted(_));
        if works && !std::mem::replace(&mut asked.working, true) {
            drop(asked);
            tokio::spawn(self.work());
        }
        Ok(())
    }

    fn close(&self) {
        self.executions.refuse_work();
        self.state.stopping.send_replace(true);
        self.state.setup.close();
        self.state.terminals.close();
    }

    async fn work(self) {
        let archive = &self.state.archive;
        loop {
            let next = archive.asked.lock().next();
            let reached = match next {
                None => return,
                Some(Next::Drain) => {
                    let drained = self.drained().await;
                    let mut asked = archive.asked.lock();
                    if let Err(why) = drained {
                        warn!(name: "archive.not_drained", error = why, "Something may still be using the workspace");
                        asked.drain = Drain::NotAsked;
                        asked.script = Script::NotAsked;
                        // Told while the lock is held, so nobody can ask again before they could have heard.
                        archive.tell(self.attempt, ArchiveReached::DrainFailed(why));
                        continue;
                    }
                    asked.drain = Drain::Done;
                    ArchiveReached::Drained
                }
                Some(Next::Script(script)) => self.script(&script).await,
            };
            archive.tell(self.attempt, reached);
        }
    }

    /// Closing each chat settles what it admitted and then ends its agent.
    async fn drained(&self) -> Result<(), String> {
        self.executions.close();
        let (agents, set_up, terminals) =
            tokio::join!(self.executions.exited(), self.state.setup.end(), self.state.terminals.stop_all());
        let left: Vec<String> = [agents, set_up, terminals].into_iter().filter_map(Result::err).collect();
        if left.is_empty() { Ok(()) } else { Err(left.join(". ")) }
    }

    /// A script that an earlier worker started isn't run again, since it may have moved or deleted things.
    async fn script(&self, script: &ArchiveScript) -> ArchiveReached {
        if let Some(earlier) = self.recorded() {
            let unseen = earlier == ArchiveReached::ScriptRunning;
            return if unseen { ArchiveReached::ScriptUnknown } else { earlier };
        }
        if let Err(error) = self.record(ArchiveReached::ScriptRunning) {
            let error = Some(format!("the archive script wasn't run, since the worker couldn't record it: {error}"));
            return ArchiveReached::ScriptEnded { code: None, error };
        }
        self.state.archive.tell(self.attempt, ArchiveReached::ScriptRunning);
        let ended = match scripts::run_archive_script(&self.state, script).await {
            Ok(code) => ArchiveReached::ScriptEnded { code, error: None },
            Err(ApiError { message, .. }) => ArchiveReached::ScriptEnded { code: None, error: Some(message) },
        };
        if let Err(error) = self.record(ended.clone()) {
            warn!(name: "archive.end_unrecorded", %error, "Another worker won't know how the archive script ended");
        }
        ended
    }

    fn recorded(&self) -> Option<ArchiveReached> {
        let read = std::fs::read(self.record_path());
        if read.as_ref().is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) {
            return None;
        }
        // Half a record still says that a worker had got as far as the script.
        let Some(Ok(ArchiveProgress { attempt, reached })) = read.ok().map(|bytes| rrpc::decode(&bytes)) else {
            return Some(ArchiveReached::ScriptUnknown);
        };
        (attempt == self.attempt).then_some(reached)
    }

    pub(super) fn record(&self, reached: ArchiveReached) -> std::io::Result<()> {
        let progress = ArchiveProgress { attempt: self.attempt, reached };
        std::fs::write(self.record_path(), rrpc::encode(progress).map_err(std::io::Error::other)?)
    }

    pub(super) fn record_path(&self) -> PathBuf {
        self.state.config.state_dir.join("archive-script")
    }
}
