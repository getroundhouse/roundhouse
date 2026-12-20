use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, ensure};
use distributions::{Plan, Target};

use super::packaging::Job;
use super::{archive, desktop};
use crate::program::{output, text};

pub(super) fn stage(job: &Job<'_>) -> anyhow::Result<()> {
    for program in &job.plan.desktop.contents.programs {
        check_runs(&job.bins().join(&program.path), job.plan.target)?;
    }
    check_runs(&desktop::onnx(job, "libonnxruntime.so")?, job.plan.target)
}

fn readelf(file: &Path, flag: &str) -> anyhow::Result<String> {
    text(Command::new("readelf").env("LC_ALL", "C").args(["--wide", flag]).arg(file))
}

/// Ubuntu 22.04's glibc. The desktop loads the system Vulkan driver and can't be linked statically.
pub(super) fn check_runs(file: &Path, target: Target) -> anyhow::Result<()> {
    let machine = match target {
        Target::LinuxAmd64 => "Advanced Micro Devices X86-64",
        Target::LinuxArm64 => "AArch64",
        _ => anyhow::bail!("not a Linux target"),
    };
    let header = readelf(file, "-h")?;
    ensure!(field(&header, "Machine")? == machine, "{} isn't for {}", file.display(), target.name());
    check_glibc(&readelf(file, "-V")?).with_context(|| format!("checking {}", file.display()))
}

fn check_glibc(versions: &str) -> anyhow::Result<()> {
    let mut found = false;
    for suffix in versions.split("GLIBC_").skip(1) {
        let version = suffix.split(|c: char| !c.is_ascii_digit() && c != '.').next().unwrap_or_default();
        if version.is_empty() {
            continue;
        }
        let parts = version.split('.').map(str::parse::<u32>).collect::<Result<Vec<_>, _>>()?;
        ensure!(parts.as_slice() <= [2, 35].as_slice(), "needs glibc {version}, newer than 2.35");
        found = true;
    }
    ensure!(found, "missing glibc versions");
    Ok(())
}

fn field<'a>(header: &'a str, key: &str) -> anyhow::Result<&'a str> {
    header
        .lines()
        .filter_map(|line| line.trim().split_once(':'))
        .find_map(|(name, value)| (name == key).then(|| value.trim()))
        .with_context(|| format!("readelf didn't report {key}"))
}

pub(super) fn check(job: &Job<'_>, full: &Path) -> anyhow::Result<()> {
    let desktop = &job.plan.desktop;
    let held = text(Command::new("unzip").arg("-Z1").arg(full))?;
    let image = format!("lib/app/{}.AppImage", desktop.package_id);
    ensure!(held.lines().any(|line| line == image), "full package has no {image}");
    let path = job.releases().join(&desktop.downloads.first().context("missing AppImage")?.file);
    // The AppImage filesystem follows the runtime's ELF section headers.
    let header = readelf(&path, "-h")?;
    let number = |key| -> anyhow::Result<u64> {
        Ok(field(&header, key)?.split_whitespace().next().context("missing ELF value")?.parse()?)
    };
    let start =
        number("Start of section headers")? + number("Size of section headers")? * number("Number of section headers")?;
    let read = |mode: &str| {
        let mut command = Command::new("unsquashfs");
        command.arg("-o").arg(start.to_string()).arg(mode).arg(&path);
        command
    };
    let folder = format!("squashfs-root/{}", desktop.program_directory);
    desktop::check_contents(&desktop.contents, &folder, &text(&mut read("-l"))?)?;
    let modes = text(&mut read("-ll"))?;
    for bin in desktop.contents.programs.iter().map(|p| p.path.as_str()).chain(["UpdateNix"]) {
        ensure!(
            modes.lines().any(|line| line.starts_with("-rwxr-xr-x ") && line.ends_with(&format!(" {folder}/{bin}"))),
            "AppImage doesn't hold {bin} executable"
        );
    }
    for notice in distributions::NOTICES {
        let bytes = output(read("-cat").arg(format!("{}/{notice}", desktop.program_directory)))?;
        ensure!(bytes == std::fs::read(job.bins().join(notice))?, "wrong {notice} in the AppImage");
    }
    linux_archives(&job.plan, &job.bins(), &job.releases())
}

pub(crate) fn linux_archives(plan: &Plan<'_>, bins: &Path, releases: &Path) -> anyhow::Result<()> {
    let hub = &plan.hub.as_ref().context("missing Linux hub")?.archive;
    archive::pack(hub, bins, releases)?;
    let worker = plan.worker.as_ref().context("missing Linux worker")?;
    archive::single(worker, &bins.join(&worker.contents.single_program()?.built_name), releases)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_highest_glibc_requirement_must_run_on_ubuntu_22_04() {
        assert!(check_glibc("Name: GLIBC_2.9  Name: GLIBC_2.35").is_ok());
        assert!(check_glibc("Name: GLIBC_2.36  Name: GLIBC_2.9").is_err());
        assert!(check_glibc("no version").is_err());
    }
}
