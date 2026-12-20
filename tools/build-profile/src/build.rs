use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};
use std::{env, thread};

use anyhow::{Context, Result, bail, ensure};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::log::{self, Metadata, Unit};
use crate::memory::Samples;

#[derive(Serialize, Deserialize)]
pub(crate) struct Profile {
    #[serde(flatten)]
    pub(crate) run: Run,
    pub(crate) versions: BTreeMap<String, String>,
    pub(crate) units: Vec<Unit>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Run {
    pub(crate) date: Date,
    pub(crate) sha: String,
    pub(crate) toolchain: String,
    pub(crate) seconds: f64,
    #[serde(rename = "anonymous")]
    pub(crate) anonymous_bytes: u64,
}

pub(crate) fn measure(output: &Path, group: &Path, metadata: &Path) -> Result<()> {
    let start = Instant::now();
    let samples = sample(group)?;
    let seconds = start.elapsed().as_secs_f64();
    let target = PathBuf::from(env::var_os("CARGO_TARGET_DIR").context("set CARGO_TARGET_DIR to a new directory")?);
    let versions = versions(output)?;
    let sha = env::var("GITHUB_SHA")?;
    let toolchain = env::var("TOOLCHAIN")?;
    let bytes = fs::read(metadata).with_context(|| format!("reading {}", metadata.display()))?;
    let packages: Metadata = serde_json::from_slice(&bytes).context("reading cargo metadata")?;
    let date = Timestamp::now().to_zoned_datetime(TimeZone::UTC).date();
    let run = Run { date, sha, toolchain, seconds, anonymous_bytes: samples.anonymous_bytes };

    let (timing, log) = reports(&target)?;
    let input = File::open(&log).with_context(|| format!("opening {}", log.display()))?;
    let units = log::read(BufReader::new(input), &packages, &samples)?;
    let profile = Profile { run, versions, units };
    fs::write(output.join("profile.json"), serde_json::to_vec_pretty(&profile)?).context("writing profile.json")?;
    fs::copy(&timing, output.join("timings.html")).with_context(|| format!("copying {}", timing.display()))?;
    Ok(())
}

fn versions(output: &Path) -> Result<BTreeMap<String, String>> {
    let text = fs::read_to_string(output.join("versions.txt")).context("reading versions.txt")?;
    text.lines()
        .map(|line| {
            let (tool, version) = line.split_once('=').context("expected tool=version in versions.txt")?;
            Ok((tool.to_owned(), version.to_owned()))
        })
        .collect()
}

fn sample(group: &Path) -> Result<Samples> {
    // Shorter links can fall between scans. Cargo records their peak independently.
    const INTERVAL: Duration = Duration::from_millis(50);
    let (send, done) = mpsc::channel();
    thread::spawn(move || {
        let _ = send.send(io::copy(&mut io::stdin().lock(), &mut io::stdout().lock()));
    });
    let mut samples = Samples::default();
    loop {
        samples.record(group, Path::new("/proc"))?;
        match done.recv_timeout(INTERVAL) {
            Ok(result) => {
                result.context("forwarding Cargo output")?;
                samples.validate()?;
                return Ok(samples);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => bail!("lost Cargo output"),
        }
    }
}

// Cargo shares a session ID between its HTML and JSONL files. Other commands can leave logs in the same Cargo home.
fn reports(target: &Path) -> Result<(PathBuf, PathBuf)> {
    let home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|path| path.join(".cargo")))
        .context("finding Cargo home")?;
    let mut pair = None;
    for entry in fs::read_dir(target.join("cargo-timings")).context("finding Cargo timings")? {
        let file = entry?;
        let name = file.file_name();
        let Some(session) = name.to_str().and_then(|s| s.strip_prefix("cargo-timing-")?.strip_suffix(".html")) else {
            continue;
        };
        ensure!(pair.is_none(), "multiple Cargo timing reports in a clean directory");
        pair = Some((file.path(), home.join("log").join(format!("{session}.jsonl"))));
    }
    pair.context("missing Cargo timing report")
}
