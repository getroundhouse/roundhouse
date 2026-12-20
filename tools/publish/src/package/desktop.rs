//! Velopack owns the full and delta packages. Read the full package name back from its feed.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, ensure};
use distributions::{ONNX_NOTICES, System};

use super::packaging::Job;
use crate::program::{copy, run, text};
use crate::release::feed::{assets_of, file_name, full_of, newest_of, parse_version};

fn dotnet() -> Command {
    let mut command = Command::new("dotnet");
    command
        .current_dir("tools/package")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_NUGET_SIGNATURE_VERIFICATION", "true");
    command
}

pub(super) fn prepare(job: &Job<'_>) -> anyhow::Result<()> {
    for (key, _) in std::env::vars_os() {
        ensure!(!key.to_string_lossy().starts_with("VPK_"), "unset {} before packaging", key.to_string_lossy());
    }
    let feed = job.releases().join(&job.plan.desktop.feed);
    if feed.try_exists()? {
        let previous = assets_of(&fs::read(&feed)?)?;
        let version = parse_version(job.plan.version)?;
        ensure!(
            newest_of(&previous)?.is_none_or(|v| v < version),
            "{} already has this version or a newer one. Choose another --out",
            feed.display()
        );
    }
    run(dotnet().args(["tool", "restore"]))
}

pub(super) fn pack(job: &Job<'_>) -> anyhow::Result<PathBuf> {
    let plan = &job.plan;
    let desktop = &plan.desktop;
    let system = plan.target.system();
    let mut command = dotnet();
    command.arg("vpk");
    match system {
        System::Mac => {}
        System::Linux => {
            command.arg("[linux]");
        }
        System::Windows => {
            command.arg("[win]");
        }
    }
    command
        .args([
            "--skip-updates",
            "pack",
            "--packId",
            desktop.package_id,
            "--packVersion",
            plan.version,
            "--packTitle",
            "Roundhouse",
            "--runtime",
            desktop.runtime,
            "--channel",
            plan.target.name(),
            "--packDir",
        ])
        .arg(job.bins())
        .args(["--mainExe", &desktop.contents.program("desktop")?.path, "--outputDir"])
        .arg(job.releases());
    options(job, &mut command)?;
    run(&mut command)?;
    check_outputs(job)
}

fn options(job: &Job<'_>, command: &mut Command) -> anyhow::Result<()> {
    match job.plan.target.system() {
        System::Mac => {
            // No installer. A root-owned copy in /Applications would ask for an admin password on every update.
            command
                .arg("--plist")
                .arg(job.staging.join("Info.plist"))
                .arg("--icon")
                .arg(job.staging.join("AppIcon.icns"))
                .args(["--signEntitlements", "Roundhouse.entitlements", "--noInst"]);
            job.signing.desktop(command);
        }
        System::Linux => {
            command.args([
                "--icon",
                "../../apps/desktop/icons/working.iconset/icon_256x256@2x.png",
                "--categories",
                "Development",
            ]);
        }
        System::Windows => {
            command.args([
                "--framework",
                job.plan.desktop.runtime_dependency.context("missing Windows runtime")?,
                "--icon",
                "../../apps/desktop/icons/AppIcon.ico",
            ]);
        }
    }
    Ok(())
}

fn check_outputs(job: &Job<'_>) -> anyhow::Result<PathBuf> {
    let plan = &job.plan;
    let desktop = &plan.desktop;
    for download in &desktop.downloads {
        ensure!(job.releases().join(&download.file).is_file(), "vpk didn't make {}", download.file);
    }
    let assets = assets_of(&fs::read(job.releases().join(&desktop.feed))?)?;
    let full = full_of(&assets, plan.version)?;
    let [asset] = full.as_slice() else { anyhow::bail!("expected one full package for {}", plan.version) };
    let name = file_name(asset)?;
    ensure!(
        Path::new(name).file_name().is_some_and(|f| f == name) && job.releases().join(name).is_file(),
        "vpk didn't make {name}"
    );
    Ok(job.releases().join(name))
}

pub(super) fn onnx(job: &Job<'_>, library: &str) -> anyhow::Result<PathBuf> {
    let folder = text(Command::new("tools/onnxruntime-fetch.sh").arg(job.plan.desktop.runtime))?;
    stage_onnx(Path::new(&folder), &job.bins(), library, Path::new("tools/package/onnxruntime"))
}

pub(super) fn stage_onnx(folder: &Path, bins: &Path, library: &str, notices: &Path) -> anyhow::Result<PathBuf> {
    let staged = bins.join(library);
    copy(&folder.join(library), &staged)?;
    for name in ONNX_NOTICES {
        let source = match *name {
            "onnxruntime-LICENSE.txt" => folder.join("LICENSE"),
            "onnxruntime-ThirdPartyNotices.txt" => folder.join("ThirdPartyNotices.txt"),
            _ => notices.join(name),
        };
        copy(&source, &bins.join(name))?;
    }
    Ok(staged)
}

/// Every program and resource must be beside the desktop, including the Eigen patches and source notice.
pub(super) fn check_contents(contents: &distributions::Contents, folder: &str, held: &str) -> anyhow::Result<()> {
    for name in contents.programs.iter().map(|p| p.path.as_str()).chain(contents.resources.iter().copied()) {
        let expected = format!("{folder}/{name}");
        ensure!(held.lines().any(|line| line == expected), "package is missing {expected}");
    }
    Ok(())
}
