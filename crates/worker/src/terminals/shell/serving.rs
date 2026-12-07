use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use portable_pty::{MasterPty, PtyPair, PtySize, PtySystem, native_pty_system};
use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::TerminalId;
use protocol::terminal::{TerminalExit, TerminalSize, TerminalUpdate};
use protocol::worker::{TerminalStart, WorkerFrame};
use terminal_state::Mirror;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use tokio::time::Instant;
use tracing::warn;

use super::front::{self, Front};
use super::starting;
use super::threads::{read_output, wait, write_typed};
use super::watching::Watching;
use crate::Timers;
use crate::serve::Outbox;
use crate::terminals::process_records::ProcessRecords;
use crate::terminals::running::{Ending, Running, ToShell};

/// Few, so a program that writes faster than the hub reads waits in the PTY, as for a slow terminal, rather than here.
const QUEUED_READS: usize = 4;
/// Only for a program the shell left running, which can hold the PTY open past the shell's end, and would otherwise
/// keep the terminal open as long as it ran.
const LAST_OUTPUT: Duration = Duration::from_secs(1);
pub(in crate::terminals) struct Serving {
    shell: Shell,
    runtime: tokio::runtime::Runtime,
    read: mpsc::Receiver<Vec<u8>>,
    told: mpsc::UnboundedReceiver<ToShell>,
    exit: oneshot::Receiver<TerminalExit>,
    ending: Ending,
}

impl Serving {
    /// Ends the shell if the terminal's thread can't start.
    pub(in crate::terminals) fn serve(self) -> Result<(), ApiError> {
        let Self { shell, runtime, read, told, exit, ending } = self;
        let pid = shell.pid;
        let served = spawn("terminal", move || runtime.block_on(shell.serve(read, told, exit, ending)));
        served.map_err(|e| {
            if let Some(pid) = pid {
                process::signal_group(pid, process::Signal::Kill);
            }
            failed("couldn't serve the terminal", &e)
        })
    }
}

/// Held while a PTY opens, since macOS's `openpty` isn't safe to call from two threads at once. A worker starts one
/// terminal at a time, but a process can serve more than one worker, as the worker's own tests do.
pub(super) static OPENING_A_PTY: Mutex<()> = Mutex::new(());

/// Blocks.
pub(in crate::terminals) fn start(
    start: TerminalStart,
    records_dir: &Path,
    starter: &Path,
    timers: Timers,
    given: &Environment,
    ending: Ending,
    outbox: Arc<Outbox>,
) -> Result<(Running, Serving), ApiError> {
    let TerminalStart { terminal, size, cwd, env, opened_at_ms } = start;
    // So a worktree that has gone is said to be, where on Windows the shell would start in the home folder, which
    // portable-pty falls back to.
    if !Path::new(&cwd).is_dir() {
        return Err(ApiError::new(ErrorCode::NotFound, format!("there's no folder at {cwd}")));
    }
    // A runtime just for the terminal, since Ghostty's terminal can't move between threads, as a task on the worker's
    // runtime does. Made here, so failing to make one fails the start.
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build();
    let runtime = runtime.map_err(|e| failed("couldn't keep what a terminal shows", &e))?;
    let pty = open_pty(&*native_pty_system(), size)?;
    let reader = pty.master.try_clone_reader().map_err(|e| failed("couldn't read the terminal", &e))?;
    let writer = pty.master.take_writer().map_err(|e| failed("couldn't write to the terminal", &e))?;
    let (output, read) = mpsc::channel(QUEUED_READS);
    let (to_program, to_type) = std::sync::mpsc::channel();
    // Before the shell, so a failure leaves nothing running. Each ends once the PTY or its channel has gone.
    spawn("terminal-reader", move || read_output(reader, &output)).map_err(|e| failed("couldn't read", &e))?;
    spawn("terminal-writer", move || write_typed(writer, &to_type)).map_err(|e| failed("couldn't write", &e))?;
    let process_records = ProcessRecords::new(records_dir, &terminal);

    let child = starting::start(&pty, starter, &cwd, &env, given);
    let child = child.map_err(|e| failed("couldn't start a shell", &e))?;
    // Only once the shell has the PTY, since its reader hears the end when nothing has it open, and then, or the PTY
    // stays open once every program in it has closed it, and the reader never hears the end.
    drop(pty.slave);
    let pid = child.pid();
    if let Some(pid) = pid {
        process_records.shell(pid);
    }
    let (exited, exit) = oneshot::channel();
    if let Err(e) = spawn("terminal-waiter", move || wait(child, exited)) {
        if let Some(pid) = pid {
            process::signal_group(pid, process::Signal::Kill);
        }
        return Err(failed("couldn't wait for the shell", &e));
    }
    let (master, stop_grace, look_every) = (pty.master, timers.terminal_stop_grace, timers.look_in_front_every);
    let front = Front::Looked(None);
    let watching = Watching::new(terminal.clone(), outbox.clone());
    let shell = Shell {
        terminal,
        size,
        master,
        pid,
        front,
        process_records,
        look_every,
        stop_grace,
        outbox,
        watching,
        to_program,
        exit: None,
    };
    let (to_shell, told) = mpsc::unbounded_channel();
    let running = Running { number: ending.number, opened_at_ms, to_shell, ended: ending.ended.subscribe() };
    Ok((running, Serving { shell, runtime, read, told, exit, ending }))
}

pub(super) fn open_pty(system: &dyn PtySystem, size: TerminalSize) -> Result<PtyPair, ApiError> {
    let _opening = OPENING_A_PTY.lock();
    system.openpty(pty_size(size)).map_err(|e| failed("couldn't open a terminal", &e))
}

fn failed(what: &str, e: &dyn std::fmt::Display) -> ApiError {
    ApiError::new(ErrorCode::Worker, format!("{what}: {e}"))
}

fn spawn(name: &str, run: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    std::thread::Builder::new().name(name.to_string()).spawn(run).map(drop)
}

pub(super) struct Shell {
    pub(super) terminal: TerminalId,
    pub(super) size: TerminalSize,
    pub(super) master: Box<dyn MasterPty + Send>,
    /// The shell's PID. The shell leads a process group.
    pid: Option<u32>,
    front: Front,
    process_records: ProcessRecords,
    look_every: Duration,
    stop_grace: Duration,
    outbox: Arc<Outbox>,
    pub(super) watching: Watching,
    /// What's typed, and the copy's answers to what the program asks of its terminal.
    pub(super) to_program: std::sync::mpsc::Sender<Vec<u8>>,
    exit: Option<TerminalExit>,
}

impl Shell {
    async fn serve(
        mut self,
        mut read: mpsc::Receiver<Vec<u8>>,
        mut told: mpsc::UnboundedReceiver<ToShell>,
        mut exit: oneshot::Receiver<TerminalExit>,
        ending: Ending,
    ) {
        // Made here, since it can't be sent between threads.
        let answers = self.to_program.clone();
        let mirror = Mirror::answering(self.size, move |answer| {
            let _ = answers.send(answer.to_vec());
        });
        match mirror {
            Ok(mut mirror) => self.until_ended(&mut mirror, &mut read, &mut told, &mut exit).await,
            Err(e) => {
                warn!(
                    name: "terminal.copy_unmade",
                    terminal = %self.terminal,
                    error = %e,
                    "Couldn't keep what a terminal shows, so its shell is ended"
                );
                self.kill();
            }
        }
        self.process_records.finished();
        ending.forget();
        let update = TerminalUpdate::Exited(self.exit.unwrap_or(TerminalExit { code: None }));
        self.outbox.send(WorkerFrame::Terminal { terminal: self.terminal.clone(), update }).await;
    }

    async fn until_ended(
        &mut self,
        mirror: &mut Mirror,
        read: &mut mpsc::Receiver<Vec<u8>>,
        told: &mut mpsc::UnboundedReceiver<ToShell>,
        exit: &mut oneshot::Receiver<TerminalExit>,
    ) {
        let (mut kill_at, mut done_at, mut read_all, mut untold) = (None, None, false, false);
        let mut look = tokio::time::interval(self.look_every);
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        while !(read_all && self.exit.is_some()) {
            // By the clock this waits on, so the two agree. Ghostty fails only when it can't allocate, which leaves the
            // copy as it is, uncompressed.
            let compress_at = mirror.compress_at(Instant::now().into_std()).ok().flatten().map(Instant::from_std);
            let picture_at = self.watching.due();
            // In this order, so neither a stop nor the end waits out a program that writes without a pause.
            tokio::select! {
                biased;
                told = told.recv(), if !untold => match told {
                    Some(ToShell::Fit(fit, reply)) => {
                        let _ = reply.send(self.fit(mirror, &fit));
                    }
                    Some(ToShell::Typed(typed)) => self.typed(mirror, &typed),
                    Some(ToShell::Asked(asked)) => asked.answer(mirror),
                    Some(ToShell::Watch(hub)) => self.watching.watch(hub),
                    Some(ToShell::Stop) => self.hang_up(&mut kill_at),
                    // Nothing can tell it anything once the worker has let go of it.
                    None => {
                        untold = true;
                        self.hang_up(&mut kill_at);
                    }
                },
                ended = &mut *exit, if self.exit.is_none() => {
                    self.exit = Some(ended.unwrap_or(TerminalExit { code: None }));
                    done_at = Some(Instant::now() + LAST_OUTPUT);
                }
                () = until(done_at) => break,
                () = until(kill_at) => {
                    self.kill();
                    kill_at = None;
                }
                // Before what's read, so a flood doesn't hold the hub's picture back.
                written = room_at(picture_at, self.watching.room()), if picture_at.is_some() => {
                    if let Some(written) = written {
                        self.watching.send(mirror, written).await;
                    }
                }
                _ = look.tick(), if cfg!(unix) && self.exit.is_none() => self.look_in_front(),
                output = read.recv(), if !read_all => match output {
                    Some(output) => self.wrote(mirror, &output),
                    None => read_all = true,
                },
                () = until(compress_at) => {
                    let _ = mirror.compress(Instant::now().into_std());
                }
            }
        }
        // The job can outlast the shell, and the PTY, which a Mac closes as the shell ends.
        #[cfg(unix)]
        if let Some(kill_at) = kill_at {
            front::outlasted_by(self.front, kill_at).await;
        }
    }

    fn hang_up(&mut self, kill_at: &mut Option<Instant>) {
        if kill_at.is_none() && self.exit.is_none() {
            // Before the shell is signalled, since the PTY says which it is only while the shell runs.
            self.look_in_front();
            self.front = Front::HungUpOn(self.front.group());
            self.signal(process::Signal::Hangup);
            *kill_at = Some(Instant::now() + self.stop_grace);
        }
    }

    /// Kills the shell, the job in front it knows of, and whatever runs in front now, such as the shell's exit trap's
    /// command.
    fn kill(&self) {
        // Before the shell is killed, as for a hangup.
        let now = front::in_front(&*self.master).filter(|now| ![self.pid, self.front.group()].contains(&Some(*now)));
        self.signal(process::Signal::Kill);
        if let Some(now) = now {
            process::signal_group(now, process::Signal::Kill);
        }
    }

    fn wrote(&mut self, mirror: &mut Mirror, output: &[u8]) {
        mirror.write(output);
        self.watching.changed(mirror);
    }

    /// Signals the shell's group only before the shell has ended, since its PID can be another process's after. A shell
    /// that's hung up on passes it on to its background jobs, but for one started to outlive it, such as with `nohup`.
    fn signal(&self, signal: process::Signal) {
        if let Some(pid) = self.pid.filter(|_| self.exit.is_none()) {
            process::signal_group(pid, signal);
        }
        if let Some(front) = self.front.group() {
            process::signal_group(front, signal);
        }
    }

    /// Records the job in front, since it can outlast the shell. Once the shell has been hung up on, the job it ran
    /// then stays recorded, as [`Front::HungUpOn`] says.
    fn look_in_front(&mut self) {
        let Front::Looked(_) = self.front else { return };
        let Some(front) = front::in_front(&*self.master) else { return };
        let front = Some(front).filter(|front| Some(*front) != self.pid);
        self.front = Front::Looked(front);
        self.process_records.front(front);
    }
}

/// Never, without a deadline.
#[expect(
    clippy::disallowed_methods,
    reason = "the deadlines a terminal waits for: the end of a stop's grace, when what hasn't ended is killed, of the \
              wait for the last of what its shell wrote, once the shell has ended, and when its history is next compressed"
)]
async fn until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

async fn room_at(due: Option<Instant>, room: Arc<Semaphore>) -> Option<OwnedSemaphorePermit> {
    until(due).await;
    room.acquire_owned().await.ok()
}

pub(super) fn pty_size(size: TerminalSize) -> PtySize {
    PtySize { rows: size.rows, cols: size.cols, pixel_width: 0, pixel_height: 0 }
}
