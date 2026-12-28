use std::future::pending;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use std::{fmt, io};

use timing::{Delays, Step, Timing};
use tokio::process::{Child, Command};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tracing::warn;

use super::super::Hub;
use super::timing;
use crate::scheduling::SessionStatus;
use crate::store::Store;

const DELAYS: Delays = Delays {
    // Work often stops for a moment, such as just before a queued prompt is sent, so the machine is kept awake across
    // that.
    linger: Duration::from_secs(30),
    // Far shorter than any machine's timer for going to sleep, so one that something else stopped is back long before
    // it's missed.
    retry: Duration::from_secs(5),
};

pub(in super::super) struct Awake {
    pub(super) changed: Notify,
    pub(super) wanted: AtomicBool,
    pub(super) holding: AtomicBool,
}

impl Default for Awake {
    fn default() -> Self {
        Self { changed: Notify::new(), wanted: AtomicBool::new(true), holding: AtomicBool::new(false) }
    }
}

impl Awake {
    pub(in super::super) fn work_changed(&self) {
        self.changed.notify_one();
    }

    pub(in super::super) fn want(&self, on: bool) {
        self.wanted.store(on, Ordering::SeqCst);
        self.changed.notify_one();
    }

    pub(in super::super) fn holding(&self) -> bool {
        self.holding.load(Ordering::SeqCst)
    }

    pub(super) fn hold(&self, at_work: bool) -> Hold {
        if !self.wanted.load(Ordering::SeqCst) {
            Hold::LetGoNow
        } else if at_work {
            Hold::Keep
        } else {
            Hold::LetGoSoon
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hold {
    Keep,
    LetGoSoon,
    LetGoNow,
}

pub(super) struct Stimulant {
    pub(super) program: PathBuf,
    pub(super) args: Vec<String>,
}

impl Stimulant {
    /// Only a Mac comes with one. A Linux server doesn't sleep by itself.
    pub(super) fn for_this_machine() -> Option<Self> {
        // `-i` rules out only the sleep that comes from nobody using the machine. The display still sleeps, and so
        // does the machine when its lid closes or its battery runs low. `-w` has it stop when this hub goes,
        // however that happens, so a hub that's killed doesn't leave the machine awake.
        let args = ["-i", "-w", &std::process::id().to_string()].map(str::to_string).to_vec();
        cfg!(target_os = "macos").then(|| Self { program: PathBuf::from("/usr/bin/caffeinate"), args })
    }

    /// Stopped when what's returned is dropped, so it can't outlive whatever is watching it.
    pub(super) fn start(&self) -> io::Result<Child> {
        Command::new(&self.program)
            .args(&self.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
    }
}

impl Hub {
    /// A follow can bring a chat news even when its agent isn't running.
    pub(super) async fn at_work(&self) -> bool {
        self.sessions.running_setups() > 0
            || self.sessions.count_chats(|chat| {
                !chat.stale
                    && (!chat.tasks.is_empty()
                        || matches!(
                            chat.status,
                            SessionStatus::Starting | SessionStatus::Working | SessionStatus::Stopping(None)
                        ))
            }) > 0
            || self.blocking(Store::follow_needs_work).await.unwrap_or(false)
    }

    pub(crate) fn keep_awake(self: &Arc<Self>) -> Option<JoinHandle<()>> {
        let stimulant = Stimulant::for_this_machine()?;
        let hub = Arc::downgrade(self);
        let at_work = move || {
            let hub = hub.upgrade();
            async move {
                match hub {
                    Some(hub) => hub.at_work().await,
                    None => false,
                }
            }
        };
        Some(tokio::spawn(hold_while(self.awake.clone(), at_work, stimulant, DELAYS)))
    }
}

/// Only this starts and stops the program, so two changes at once can't leave it running with no work, or stopped with
/// some.
pub(super) async fn hold_while<F: Future<Output = bool>>(
    awake: Arc<Awake>,
    at_work: impl Fn() -> F,
    stimulant: Stimulant,
    delays: Delays,
) {
    let mut held: Option<Child> = None;
    let mut timing = Timing::default();
    let mut trouble = Trouble::default();
    loop {
        match timing.step(awake.hold(at_work().await), held.is_some(), Instant::now(), delays) {
            Step::Start => match stimulant.start() {
                Ok(child) => held = Some(child),
                Err(e) => {
                    timing.failed(Instant::now(), delays);
                    trouble.say(&stimulant, &format_args!("it couldn't start: {e}"));
                }
            },
            Step::Stop => {
                if let Some(mut child) = held.take() {
                    let _ = child.kill().await;
                }
                trouble = Trouble::default();
            }
            Step::Nothing => {}
        }
        awake.holding.store(held.is_some(), Ordering::SeqCst);
        tokio::select! {
            () = awake.changed.notified() => {}
            () = until(timing.next_step_at()) => {}
            exit = exited(&mut held) => {
                held = None;
                timing.failed(Instant::now(), delays);
                match exit {
                    Ok(status) => trouble.say(&stimulant, &format_args!("it stopped by itself, with {status}")),
                    Err(e) => trouble.say(&stimulant, &format_args!("it can't be watched: {e}")),
                }
            }
        }
    }
}

#[expect(clippy::disallowed_methods, reason = "the time the next step of keeping the machine awake is due at")]
async fn until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => pending().await,
    }
}

async fn exited(held: &mut Option<Child>) -> io::Result<ExitStatus> {
    match held {
        Some(child) => child.wait().await,
        None => pending().await,
    }
}

#[derive(Default)]
struct Trouble {
    pub(super) said: bool,
}

impl Trouble {
    pub(super) fn say(&mut self, stimulant: &Stimulant, problem: &dyn fmt::Display) {
        if !std::mem::replace(&mut self.said, true) {
            let program = stimulant.program.display();
            warn!(
                name: "awake.failed",
                program = %program,
                error = %problem,
                "What keeps this machine awake isn't, and will be started again"
            );
        }
    }
}
