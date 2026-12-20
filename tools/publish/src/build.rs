//! Use Cargo's reported paths so a target directory or an explicit Windows target works the same as a native build.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, ensure};
use distributions::{LIBRARY, Plan, Program, System, Target};
use serde_json::Value;

use crate::program::{copy, output, text};
use crate::{built, release};

pub(crate) struct Stamp {
    pub(crate) version: String,
    pub(crate) build: String,
    number: String,
}

impl Stamp {
    pub(crate) fn read(allow_dirty: bool) -> anyhow::Result<Self> {
        let version = distributions::version(Path::new("."))?;
        // The date orders hubs across branches where commit counts disagree.
        let mut number = text(Command::new("git").args(["log", "-1", "--format=%ct"]))?;
        let mut build = version.clone();
        if !text(Command::new("git").args(["status", "--porcelain"]))?.is_empty() {
            ensure!(allow_dirty, "this checkout has uncommitted changes. Commit them or use --allow-dirty");
            let now = jiff::Timestamp::now();
            number = now.as_second().to_string();
            build = format!("{version}-dirty-{}", now.strftime("%Y%m%d%H%M%S"));
        }
        Ok(Self { version, build, number })
    }
}

pub(crate) fn native() -> anyhow::Result<Target> {
    use std::env::consts::{ARCH, OS};
    let system = match OS {
        "windows" => "win",
        other => other,
    };
    let cpu = match ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        other => other,
    };
    Target::named(&format!("{system}-{cpu}")).with_context(|| format!("no releases for {OS} {ARCH}"))
}

pub(crate) fn build(stamp: &Stamp, dest: &Path, providers: bool) -> anyhow::Result<()> {
    let target = native()?;
    let plan = target.plan(&stamp.version);
    if let Ok(triple) = std::env::var("CARGO_BUILD_TARGET") {
        ensure!(triple == plan.rust_target, "build on {} to run the binaries, not {triple}", plan.rust_target);
    }
    fs::create_dir_all(dest)?;
    if providers {
        return build_providers(stamp, &plan, dest);
    }
    // Compile the worker alone so Cargo can't unify its features with the hub's or the desktop's.
    let (worker, rest): (Vec<_>, Vec<_>) =
        plan.desktop.contents.programs.iter().partition(|p| p.package == "worker-app");
    if let Some(archive) = &plan.worker {
        check_worker(archive.contents.single_program()?)?;
    }
    compile(stamp, &worker, dest, false)?;
    compile(stamp, &rest, dest, target.system() == System::Mac)?;
    let daemon = dest.join(&plan.desktop.contents.program("daemon")?.built_name);
    let path = dest.join("floors.json");
    fs::write(&path, output(Command::new(daemon).arg("floors"))?)?;
    release::Floors::read(&path)?;
    Ok(())
}

/// Check the normal dependencies Cargo resolved for the isolated sandbox build on this target.
fn check_worker(worker: &Program) -> anyhow::Result<()> {
    let dependencies = text(Command::new("cargo").env("CARGO_RESOLVER_FEATURE_UNIFICATION", "selected").args([
        "tree",
        "--locked",
        "-p",
        worker.package,
        "--edges",
        "normal",
        "--prefix",
        "none",
        "--format",
        "{p}",
    ]))?;
    for line in dependencies.lines() {
        if let Some(name @ ("hub" | "daemon" | "cli" | "duckdb" | "libduckdb-sys")) = line.split_whitespace().next() {
            anyhow::bail!("the sandbox worker depends on {name}");
        }
    }
    Ok(())
}

fn build_providers(stamp: &Stamp, plan: &Plan<'_>, dest: &Path) -> anyhow::Result<()> {
    let programs: Vec<_> = plan.providers.iter().flat_map(|p| &p.archive.contents.programs).collect();
    if !programs.is_empty() {
        compile(stamp, &programs, dest, false)?;
    }
    let mut described = Vec::new();
    for provider in &plan.providers {
        let program = dest.join(&provider.archive.contents.single_program()?.built_name);
        let said: Value = serde_json::from_slice(&output(Command::new(&program).arg("describe"))?)?;
        ensure!(said["name"] == provider.name, "{} reported {said}", program.display());
        described.push(said);
    }
    let path = dest.join("providers.json");
    fs::write(&path, serde_json::to_vec(&described)?)?;
    built::read(&path)?;
    Ok(())
}

fn compile(stamp: &Stamp, programs: &[&Program], dest: &Path, library: bool) -> anyhow::Result<()> {
    let mut cargo = Command::new("cargo");
    cargo
        .args(["build", "--locked", "--release", "--message-format=json-render-diagnostics"])
        .env("CARGO_RESOLVER_FEATURE_UNIFICATION", "selected")
        .env("ROUNDHOUSE_BUILD", &stamp.build)
        .env("ROUNDHOUSE_BUILD_NUMBER", &stamp.number);
    for program in programs {
        cargo.args(["-p", program.package, "--bin", program.binary]);
    }
    let bytes = output(&mut cargo)?;
    let mut needed: Vec<_> = programs.iter().map(|p| p.binary).collect();
    let mut library_found = false;
    for message in serde_json::Deserializer::from_slice(&bytes).into_iter::<Value>() {
        let message = message?;
        if let (Some(name), Some(exe)) = (message["target"]["name"].as_str(), message["executable"].as_str())
            && let Some(at) = needed.iter().position(|&n| n == name)
        {
            let file = Path::new(exe);
            copy(file, &dest.join(file.file_name().context("Cargo returned an empty program path")?))?;
            needed.remove(at);
        }
        if library
            && message["package_id"].as_str().is_some_and(|id| id.contains("/crates/now-playing#"))
            && let Some(out) = message["out_dir"].as_str()
        {
            copy(&Path::new(out).join(LIBRARY), &dest.join(LIBRARY))?;
            library_found = true;
        }
    }
    ensure!(needed.is_empty(), "Cargo didn't build {needed:?}");
    ensure!(!library || library_found, "Cargo didn't build {LIBRARY}");
    Ok(())
}

pub(crate) fn target_directory() -> anyhow::Result<PathBuf> {
    let metadata: Value = serde_json::from_slice(&output(Command::new("cargo").args([
        "metadata",
        "--no-deps",
        "--locked",
        "--format-version",
        "1",
    ]))?)?;
    let root = Path::new(metadata["target_directory"].as_str().context("Cargo reported no target directory")?);
    Ok(root.to_owned())
}
