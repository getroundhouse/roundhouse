use std::path::Path;

use process::Program;

use super::Config;
use crate::Deleter;

pub(super) fn config(dir: &Path) -> Config {
    std::fs::create_dir_all(dir.join("state")).unwrap();
    Config {
        clis: agents_managed::AgentClis::new(None, Some("claude".into()), Some("codex".into()), Some("agy".into())),
        deleter: Deleter(Program::new("/bin/rm", ["-rf", "--"])),
        ..Config::for_test(dir, crate::testing::given())
    }
}

/// Wait for the newline so a partial write can't identify a different process.
#[cfg(unix)]
pub(super) async fn recorded_pid(file: &Path) -> u32 {
    waiting::task::wait_ok(|| {
        let said = std::fs::read_to_string(file).unwrap_or_default();
        said.strip_suffix('\n').and_then(|pid| pid.parse().ok()).ok_or("the script to say its PID")
    })
    .await
}
