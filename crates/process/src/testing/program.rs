//! A child forked on another test's thread inherits every file this process has open, and on Linux running a file
//! that's open for writing fails with "text file busy", so on Unix another process writes the program.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;
#[cfg(unix)]
use std::process::Command;

pub fn write_program(path: &Path, body: impl AsRef<[u8]>) -> io::Result<()> {
    let mut source = OsString::from(path.as_os_str());
    source.push(".source");
    fs::write(&source, body)?;
    let installed = install_program(Path::new(&source), path);
    fs::remove_file(&source)?;
    installed
}

/// What was at `path` is removed first, rather than written over, since a process may be running it.
#[cfg(unix)]
pub fn install_program(source: &Path, path: &Path) -> io::Result<()> {
    removed(path)?;
    let status = Command::new("install").args(["-m", "755"]).arg(source).arg(path).status()?;
    if !status.success() {
        return Err(io::Error::other(format!("install {} exited with {status}", path.display())));
    }
    Ok(())
}

/// A child on Windows inherits only the handles it's handed, so this process can write the copy itself. One Windows
/// won't remove while it runs is renamed aside, which Windows allows.
#[cfg(windows)]
pub fn install_program(source: &Path, path: &Path) -> io::Result<()> {
    if removed(path).is_err() {
        fs::rename(path, aside(path))?;
    }
    fs::copy(source, path).map(drop)
}

#[cfg(windows)]
fn aside(path: &Path) -> std::path::PathBuf {
    let named = |n: u32| {
        let mut name = OsString::from(path.as_os_str());
        name.push(format!(".replaced-{n}"));
        std::path::PathBuf::from(name)
    };
    (0..u32::MAX).map(named).find(|aside| !aside.exists()).unwrap_or_default()
}

fn removed(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        Ok(()) | Err(_) => Ok(()),
    }
}

// The program is a shell script, which only a Unix runs.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_program_written_runs_at_once_and_replaces_the_one_before() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("says");

        write_program(&program, "#!/bin/sh\necho first\n").unwrap();
        let first = Command::new(&program).output().unwrap();
        write_program(&program, "#!/bin/sh\necho second\n").unwrap();
        let second = Command::new(&program).output().unwrap();

        assert_eq!(String::from_utf8_lossy(&first.stdout), "first\n");
        assert_eq!(String::from_utf8_lossy(&second.stdout), "second\n");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "only the program is left");
    }
}
