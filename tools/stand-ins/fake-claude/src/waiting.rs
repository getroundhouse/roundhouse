//! While a command waits on a file, a prompt that reaches the agent makes `FILE.prompted`, since a prompt the hub has
//! recorded may not have reached the agent yet.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use parking_lot::Mutex;

use crate::turn::Turn;
use crate::{Input, Prompt, pause};

static WAITING_ON: Mutex<Option<PathBuf>> = Mutex::new(None);

const POLL: Duration = Duration::from_millis(20);

/// The command waits on the file for as long as this is held.
pub(crate) struct WaitingOn(PathBuf);

impl WaitingOn {
    pub(crate) fn file(file: &Path) -> Self {
        *WAITING_ON.lock() = Some(file.to_path_buf());
        Self(file.to_path_buf())
    }

    pub(crate) fn made(&self) -> bool {
        self.0.exists()
    }
}

impl Drop for WaitingOn {
    fn drop(&mut self) {
        *WAITING_ON.lock() = None;
    }
}

/// Makes `FILE.prompted` while a command waits on a file. It's called only once the prompt is queued, so the turn takes
/// it in however soon after the command ends.
pub(crate) fn a_prompt_is_queued() {
    if let Some(file) = WAITING_ON.lock().as_deref() {
        std::fs::write(format!("{}.prompted", file.display()), "").unwrap();
    }
}

/// Each chunk is made only once the one before has gone, so the message ends as soon as FILE exists. The text is what
/// follows the last colon, since a path on Windows has one after its drive.
pub(crate) fn until(file_and_text: &str) -> impl Iterator<Item = String> + use<> {
    let (file, text) = file_and_text.rsplit_once(':').unwrap();
    let said = PathBuf::from(format!("{file}.said"));
    let (waiting, text) = (WaitingOn::file(Path::new(file)), text.to_string());
    (0..).map_while(move |i| {
        if i > 0 {
            let mut said = std::fs::OpenOptions::new().create(true).append(true).open(&said).unwrap();
            std::io::Write::write_all(&mut said, b"said\n").unwrap();
        }
        (!waiting.made()).then(|| format!("{text}{i} "))
    })
}

/// With no `file`, it runs until the turn is interrupted. Returns true if it was.
pub(crate) fn hang(
    turn: &mut Turn,
    file: Option<&Path>,
    rx: &Receiver<Input>,
    queued: &mut VecDeque<Prompt>,
    eof: &mut bool,
) -> bool {
    let tool_use_id = turn.tool_use("hang");
    let interrupted = match file {
        Some(file) => pause_until_made(file, rx, queued, eof),
        None => pause_until(|| false, rx, queued, eof),
    };
    if interrupted {
        turn.tool_result(&tool_use_id, "stopped", true);
        return true;
    }
    turn.tool_result(&tool_use_id, "finished hanging", false);
    false
}

/// Returns true if the turn was interrupted first.
pub(crate) fn pause_until_made(
    file: &Path,
    rx: &Receiver<Input>,
    queued: &mut VecDeque<Prompt>,
    eof: &mut bool,
) -> bool {
    let waiting = WaitingOn::file(file);
    pause_until(|| waiting.made(), rx, queued, eof)
}

/// Input closing doesn't end it, as it doesn't end the real CLI's tool. Returns true if the turn was interrupted first.
fn pause_until(done: impl Fn() -> bool, rx: &Receiver<Input>, queued: &mut VecDeque<Prompt>, eof: &mut bool) -> bool {
    while !done() {
        if pause(rx, POLL, queued, eof) {
            return true;
        }
    }
    false
}
