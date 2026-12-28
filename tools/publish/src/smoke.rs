//! Run on the native builder even when packaging runs on a different processor.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context as _, ensure};
use clap::{Args, ValueEnum};
use distributions::{Archive, Contents, Smoke, System};

use crate::program::{run, text, version};
use crate::{build, built, package};

#[derive(Clone, Copy, ValueEnum)]
enum Source {
    /// Native build output. Linux checks the hub and worker after packing and extracting them.
    Build,
    /// Installed programs beside the desktop executable.
    Desktop,
    /// The standalone hub and any sandbox worker in releases/.
    Archives,
    /// Provider package directory with providers.json and releases/.
    Providers,
}

#[derive(Args)]
pub(crate) struct SmokeTest {
    bins: PathBuf,
    #[arg(long, value_enum, default_value = "build")]
    from: Source,
    #[arg(long)]
    build: String,
    /// Isolated home, logs and scratch files.
    #[arg(long)]
    work: PathBuf,
}

impl SmokeTest {
    pub(crate) fn run(mut self) -> anyhow::Result<()> {
        self.work = std::path::absolute(&self.work)?;
        fs::create_dir_all(&self.work)?;
        let version = self.build.split_once("-dirty-").map_or(self.build.as_str(), |(version, _)| version);
        let plan = build::native()?.plan(version);
        let releases = match self.from {
            Source::Providers => {
                ensure!(!plan.providers.is_empty(), "no providers on this platform");
                for provider in &plan.providers {
                    self.archive(&self.bins.join("releases"), &provider.archive)?;
                }
                return Ok(());
            }
            Source::Build if plan.target.system() == System::Linux => {
                // The packager runs on amd64, so exercise the same archives here on the target processor.
                package::linux_archives(&plan, &self.bins, &self.work)?;
                &self.work
            }
            Source::Archives => &self.bins,
            Source::Build | Source::Desktop => {
                return self.check(&self.bins, plan.desktop.smoke, &plan.desktop.contents);
            }
        };
        let hub = plan.hub.context("no standalone hub on this platform")?;
        self.archive(releases, &hub.archive)?;
        if let Some(worker) = plan.worker {
            self.archive(releases, &worker)?;
        }
        Ok(())
    }

    fn archive(&self, releases: &Path, archive: &Archive) -> anyhow::Result<()> {
        let folder = self.work.join(format!("{}.unpacked", archive.file));
        fs::create_dir(&folder)?;
        run(Command::new("tar").arg("-xzf").arg(releases.join(&archive.file)).arg("-C").arg(&folder))?;
        self.check(&folder, archive.smoke, &archive.contents)
    }

    fn check(&self, folder: &Path, smoke: Smoke, contents: &Contents) -> anyhow::Result<()> {
        match smoke {
            Smoke::VersionsAndHubLifecycle => self.local(folder, contents),
            Smoke::WorkerTicketAndHelpers => self.sandbox(&folder.join(&contents.single_program()?.path)),
            Smoke::DescribeProvider => {
                let program = folder.join(&contents.single_program()?.path);
                let said: built::Built = serde_json::from_str(&text(Command::new(&program).arg("describe"))?)?;
                let expected = built::read(&self.bins.join("providers.json"))?;
                ensure!(expected.contains(&said), "{} disagrees with providers.json", program.display());
                Ok(())
            }
        }
    }

    fn local(&self, bins: &Path, contents: &Contents) -> anyhow::Result<()> {
        let plain = matches!(self.from, Source::Build);
        let checked = |name: &str| -> anyhow::Result<PathBuf> {
            let program = contents.program(name)?;
            let path = bins.join(if plain { &program.built_name } else { &program.path });
            version(&path, program.binary, &self.build)?;
            Ok(path)
        };
        let daemon = checked("daemon")?;
        let worker = checked("worker-app")?;
        let cli = checked("cli")?;
        text(Command::new(&worker).args(["worker", "--help"]))?;
        absent(&worker, "hub")?;
        absent(&daemon, "worker")?;
        let command = || {
            let mut command = Command::new(&cli);
            command
                .env("ROUNDHOUSE_HOME", self.work.join("home"))
                .env("ROUNDHOUSE_WORKSPACES", self.work.join("workspaces"));
            command
        };
        let status = run(command().args(["device", "list"])).and_then(|()| text(command().args(["hub", "status"])));
        let stopped = run(command().args(["hub", "stop"]));
        let status = status?;
        stopped?;
        println!("{status}");
        fs::write(self.work.join("status.txt"), &status)?;
        ensure!(status.contains(&format!(" version {} ", self.build)), "unexpected hub version in {status}");
        Ok(())
    }

    fn sandbox(&self, worker: &Path) -> anyhow::Result<()> {
        version(worker, "roundhoused", &self.build)?;
        absent(worker, "hub")?;
        for role in [
            "codex-credential",
            "git-credential",
            "computer-helper",
            "delete",
            "start-in-session",
            "print-environment",
            "end-worker",
        ] {
            text(Command::new(worker).args([role, "--help"]))?;
        }
        // No hub runs in the sandbox check. EOF must reach the ticket reader after the worker parses its arguments.
        let output = Command::new(worker)
            .args(["worker", "--ticket", "-", "--state-dir"])
            .arg(self.work.join("state"))
            .arg("--workspaces-root")
            .arg(self.work.join("workspaces"))
            .arg("--clones-dir")
            .arg(self.work.join("clones"))
            .stdin(Stdio::null())
            .output()?;
        let error = String::from_utf8_lossy(&output.stderr);
        ensure!(
            !output.status.success() && error.contains("reading the ticket"),
            "expected a ticket error, got {error}"
        );
        Ok(())
    }
}

fn absent(program: &Path, role: &str) -> anyhow::Result<()> {
    let status = Command::new(program).args([role, "--help"]).output()?.status;
    ensure!(!status.success(), "{} includes {role}", program.display());
    Ok(())
}
