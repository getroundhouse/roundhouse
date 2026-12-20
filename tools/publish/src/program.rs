//! Programs used to make a release. Keep stdout available for the one value a CI step reads.

use std::path::Path;
use std::process::{Command, Output, Stdio};

use anyhow::{Context as _, ensure};

pub(crate) fn run(command: &mut Command) -> anyhow::Result<()> {
    let status = command.status().with_context(|| format!("running {command:?}"))?;
    ensure!(status.success(), "{command:?} ended with {status}");
    Ok(())
}

pub(crate) fn capture(command: &mut Command) -> anyhow::Result<Output> {
    let output = command.output().with_context(|| format!("running {command:?}"))?;
    ensure!(
        output.status.success(),
        "{command:?} ended with {}. {}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
    );
    Ok(output)
}

pub(crate) fn text(command: &mut Command) -> anyhow::Result<String> {
    Ok(String::from_utf8(capture(command)?.stdout)?.trim().to_string())
}

pub(crate) fn output(command: &mut Command) -> anyhow::Result<Vec<u8>> {
    Ok(capture(command.stderr(Stdio::inherit()))?.stdout)
}

pub(crate) fn copy(from: &Path, to: &Path) -> anyhow::Result<()> {
    std::fs::copy(from, to).with_context(|| format!("copying {} to {}", from.display(), to.display()))?;
    Ok(())
}

pub(crate) fn version(program: &Path, name: &str, build: &str) -> anyhow::Result<()> {
    // Even --version can hand off to the service's installed CLI. Check the copy we just built.
    let home = tempfile::tempdir()?;
    let said = text(Command::new(program).env("ROUNDHOUSE_HOME", home.path()).arg("--version"))?;
    ensure!(said == format!("{name} {build}"), "{} said {said:?}, expected {name} {build}", program.display());
    Ok(())
}
