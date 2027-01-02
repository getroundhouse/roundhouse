//! Use Cargo's reported paths so a target directory or an explicit Windows target works the same as a native build.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, ensure};
use distributions::{LIBRARY, Plan, Program, System, Target};
use serde_json::Value;

use crate::program::{copy, output, run, text};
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

fn native_plan(version: &str) -> anyhow::Result<Plan<'_>> {
    let plan = native()?.plan(version);
    if let Ok(triple) = std::env::var("CARGO_BUILD_TARGET") {
        ensure!(triple == plan.rust_target, "build on {} to run the binaries, not {triple}", plan.rust_target);
    }
    Ok(plan)
}

// Each group gets a Cargo invocation so the hub and desktop can't enable features in workers or providers.
struct Groups<'a> {
    worker: Vec<&'a Program>,
    app: Vec<&'a Program>,
    providers: Vec<&'a Program>,
}

impl<'a> Groups<'a> {
    fn for_plan(plan: &'a Plan<'_>) -> Self {
        let (worker, app) = plan.desktop.contents.programs.iter().partition(|p| p.package == "worker-app");
        let providers = plan.providers.iter().flat_map(|p| &p.archive.contents.programs).collect();
        Self { worker, app, providers }
    }
}

pub(crate) fn check() -> anyhow::Result<()> {
    // A fixed stamp exercises the release entry points even in a shallow or dirty checkout.
    let plan = native_plan("0.1.0")?;
    let groups = Groups::for_plan(&plan);
    check_worker(&plan)?;
    for programs in [&groups.worker, &groups.app, &groups.providers] {
        if !programs.is_empty() {
            run(cargo("check", programs).env("ROUNDHOUSE_BUILD", plan.version).env("ROUNDHOUSE_BUILD_NUMBER", "1"))?;
        }
    }
    run(cargo("check", &[]).args(["-p", env!("CARGO_PKG_NAME")]))
}

pub(crate) fn build(stamp: &Stamp, dest: &Path, providers: bool) -> anyhow::Result<()> {
    let plan = native_plan(&stamp.version)?;
    let groups = Groups::for_plan(&plan);
    fs::create_dir_all(dest)?;
    if providers {
        if !groups.providers.is_empty() {
            compile(stamp, &groups.providers, dest, false)?;
        }
        return describe_providers(&plan, dest);
    }
    check_worker(&plan)?;
    compile(stamp, &groups.worker, dest, false)?;
    compile(stamp, &groups.app, dest, plan.target.system() == System::Mac)?;
    let daemon = dest.join(&plan.desktop.contents.program("daemon")?.built_name);
    let path = dest.join("floors.json");
    fs::write(&path, output(Command::new(daemon).arg("floors"))?)?;
    release::Floors::read(&path)?;
    Ok(())
}

/// Check the normal dependencies Cargo resolved for the isolated sandbox build on this target.
fn check_worker(plan: &Plan<'_>) -> anyhow::Result<()> {
    let Some(archive) = &plan.worker else { return Ok(()) };
    let worker = archive.contents.single_program()?;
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

fn describe_providers(plan: &Plan<'_>, dest: &Path) -> anyhow::Result<()> {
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

fn cargo(action: &str, programs: &[&Program]) -> Command {
    let mut cargo = Command::new("cargo");
    cargo.args([action, "--locked", "--release"]).env("CARGO_RESOLVER_FEATURE_UNIFICATION", "selected");
    // rustc optimizes release code without passing an optimization level to the Mac linker. Fold identical
    // functions in the binaries we ship and skip that work on development builds.
    cargo.env("CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS", "-C link-arg=-Wl,-deduplicate");
    for program in programs {
        cargo.args(["-p", program.package, "--bin", program.binary]);
    }
    cargo
}

fn compile(stamp: &Stamp, programs: &[&Program], dest: &Path, library: bool) -> anyhow::Result<()> {
    let mut cargo = cargo("build", programs);
    cargo
        .arg("--message-format=json-render-diagnostics")
        .env("ROUNDHOUSE_BUILD", &stamp.build)
        .env("ROUNDHOUSE_BUILD_NUMBER", &stamp.number);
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
    let metadata: Value = metadata()?;
    let root = Path::new(metadata["target_directory"].as_str().context("Cargo reported no target directory")?);
    Ok(root.to_owned())
}

pub(crate) fn metadata<T: serde::de::DeserializeOwned>() -> anyhow::Result<T> {
    let bytes = output(Command::new("cargo").args([
        "metadata",
        "--no-deps",
        "--locked",
        "--offline",
        "--format-version",
        "1",
    ]))?;
    serde_json::from_slice(&bytes).context("reading Cargo workspace metadata")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_worker_is_alone_and_only_targets_with_providers_build_them() {
        for target in Target::ALL {
            let plan = target.plan("0.1.42");
            let groups = Groups::for_plan(&plan);
            let packages = |programs: &[&Program]| programs.iter().map(|p| p.package).collect::<Vec<_>>();
            assert_eq!(packages(&groups.worker), ["worker-app"]);
            assert_eq!(packages(&groups.app), ["desktop", "daemon", "cli"]);
            if target.system() == System::Windows {
                assert!(groups.providers.is_empty());
            } else {
                assert_eq!(packages(&groups.providers), ["microsandbox-provider"]);
            }
            for action in ["check", "build"] {
                let worker = cargo(action, &groups.worker);
                assert!(worker.get_args().eq([
                    action,
                    "--locked",
                    "--release",
                    "-p",
                    "worker-app",
                    "--bin",
                    "roundhouse-worker"
                ]));
                assert!(worker.get_envs().any(|(key, value)| {
                    key == "CARGO_RESOLVER_FEATURE_UNIFICATION" && value == Some("selected".as_ref())
                }));
            }
        }
    }
}
