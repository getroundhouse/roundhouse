use std::io;
use std::time::{Duration, Instant};

/// Far longer than a forked child takes to exec, which is all a busy program waits for.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Linux won't run a file while anything has it open for writing, and a fork on another thread while it was being
/// written leaves the child holding it until the child execs.
#[expect(
    clippy::disallowed_methods,
    reason = "the pace a program that's busy is run again at, until whatever holds it open for writing lets go"
)]
pub fn run_once_not_busy<T>(mut run: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let deadline = Instant::now() + BUSY_TIMEOUT;
    loop {
        match run() {
            Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            ran => return ran,
        }
    }
}

pub fn check_version(program: &std::path::Path, expected: &str) -> io::Result<()> {
    let mut command = std::process::Command::new(program);
    command.arg("--version").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    crate::without_window(&mut command);
    let output = run_once_not_busy(|| command.output())?;
    // One that was ended said nothing of its build, so it isn't taken for another build. A Mac ends a program it won't
    // run, such as one in a bundle that's no longer as it was signed.
    if !output.status.success() {
        return Err(io::Error::other(format!("{} didn't say which build it is: {}", program.display(), output.status)));
    }
    let said = String::from_utf8_lossy(&output.stdout);
    if said.trim() == expected {
        return Ok(());
    }
    Err(io::Error::other(format!("{} says it's {:?}, not {expected:?}", program.display(), said.trim())))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// Ends without success when it's asked anything but to print its environment, as it is here, and says nothing.
    const ENDS_WITHOUT_SUCCESS: &str = env!("CARGO_BIN_FILE_ENVIRONMENT_PRINTER_environment_printer");

    /// As a program does that the system ends rather than let run.
    #[test]
    fn a_program_that_ends_without_success_is_said_to_have_rather_than_to_be_another_build() {
        let program = Path::new(ENDS_WITHOUT_SUCCESS);

        let ended = check_version(program, "program 1.2").unwrap_err().to_string();

        assert!(ended.contains(&program.display().to_string()), "{ended}");
        assert!(ended.contains("didn't say which build it is"), "{ended}");
    }
}
