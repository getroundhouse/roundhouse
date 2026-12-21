use std::fs::File;
use std::io::Read as _;
use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, ensure};
use distributions::{Contents, DownloadFormat, Target};

use super::desktop;
use super::packaging::Job;
use crate::program::{output, text};

pub(super) fn stage(job: &Job<'_>) -> anyhow::Result<()> {
    for program in &job.plan.desktop.contents.programs {
        check_machine(&job.bins().join(&program.path), job.plan.target)?;
    }
    check_machine(&desktop::onnx(job, "onnxruntime.dll")?, job.plan.target)
}

fn check_machine(file: &Path, target: Target) -> anyhow::Result<()> {
    let mut bytes = Vec::new();
    File::open(file)?.take(4096).read_to_end(&mut bytes)?;
    ensure!(machine(&bytes) == Some(target), "{} isn't for {}", file.display(), target.name());
    Ok(())
}

fn machine(bytes: &[u8]) -> Option<Target> {
    let offset = usize::try_from(u32::from_le_bytes(bytes.get(0x3c..0x40)?.try_into().ok()?)).ok()?;
    let header = bytes.get(offset..)?;
    if !bytes.starts_with(b"MZ") || !header.starts_with(b"PE\0\0") {
        return None;
    }
    match u16::from_le_bytes(header.get(4..6)?.try_into().ok()?) {
        0x8664 => Some(Target::WinAmd64),
        0xaa64 => Some(Target::WinArm64),
        _ => None,
    }
}

pub(super) fn check(job: &Job<'_>, full: &Path, built: &Path) -> anyhow::Result<()> {
    let desktop = &job.plan.desktop;
    let held = text(Command::new("unzip").arg("-Z1").arg(full))?;
    let suffix = format!("/{}", desktop.contents.program("desktop")?.path);
    let mut folders = held.lines().filter_map(|path| path.strip_suffix(&suffix));
    let folder = folders.next().context("no Windows app in the full package")?;
    ensure!(folders.next().is_none(), "more than one Windows app in the full package");
    desktop::check_contents(&desktop.contents, folder, &held)?;
    // Windows runs the native smoke check before Linux packages these binaries.
    check_programs(full, folder, built, &desktop.contents)?;
    for download in &desktop.downloads {
        if matches!(download.format, DownloadFormat::Portable) {
            check_programs(&job.releases().join(&download.file), "current", built, &desktop.contents)?;
        }
    }
    let read = |name: &str| output(Command::new("unzip").arg("-p").arg(full).arg(format!("{folder}/{name}")));
    for notice in distributions::NOTICES {
        ensure!(read(notice)? == std::fs::read(job.bins().join(notice))?, "wrong {notice} in the full package");
    }
    let spec = String::from_utf8(read("sq.version")?)?;
    let runtime = desktop.runtime_dependency.context("missing Windows runtime")?;
    let required =
        spec.split_once("<runtimeDependencies>").and_then(|(_, rest)| rest.split_once("</runtimeDependencies>"));
    ensure!(required.is_some_and(|(list, _)| list.contains(runtime)), "Setup doesn't request {runtime}");
    Ok(())
}

fn check_programs(package: &Path, folder: &str, built: &Path, contents: &Contents) -> anyhow::Result<()> {
    let mut zip = zip::ZipArchive::new(File::open(package)?)?;
    let mut original = vec![0; 64 * 1024];
    let mut packaged = vec![0; original.len()];
    for program in &contents.programs {
        let path = format!("{folder}/{}", program.path);
        let mut entry = zip.by_name(&path).with_context(|| format!("reading {path} in {}", package.display()))?;
        let mut source = File::open(built.join(&program.built_name))?;
        ensure!(entry.size() == source.metadata()?.len(), "wrong size for {path} in {}", package.display());
        loop {
            let n = source.read(&mut original)?;
            if n == 0 {
                break;
            }
            entry.read_exact(&mut packaged[..n])?;
            ensure!(packaged[..n] == original[..n], "{path} in {} differs from the Windows build", package.display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_windows_binary_has_to_have_a_known_machine_in_its_pe_header() {
        let mut bytes = [0; 100];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60] = 80;
        bytes[80..86].copy_from_slice(b"PE\0\0\x64\x86");
        assert_eq!(machine(&bytes), Some(Target::WinAmd64));
        bytes[84..86].copy_from_slice(&0xaa64_u16.to_le_bytes());
        assert_eq!(machine(&bytes), Some(Target::WinArm64));
        assert_eq!(machine(&bytes[..85]), None);
        bytes[60] = 255;
        assert_eq!(machine(&bytes), None);
    }

    #[test]
    fn a_replaced_worker_of_the_same_size_fails_the_package_check() {
        use std::io::Write as _;

        use zip::write::SimpleFileOptions;

        let dir = tempfile::tempdir().unwrap();
        let contents = Target::WinArm64.plan("0.1.42").desktop.contents;
        let package = dir.path().join("portable.zip");
        let mut zip = zip::ZipWriter::new(File::create(&package).unwrap());
        for program in &contents.programs {
            let bytes = program.binary.as_bytes();
            std::fs::write(dir.path().join(&program.built_name), bytes).unwrap();
            zip.start_file(format!("current/{}", program.path), SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        let check = || check_programs(&package, "current", dir.path(), &contents);
        check().unwrap();
        let worker = contents.program("worker-app").unwrap();
        std::fs::write(dir.path().join(&worker.built_name), vec![0; worker.binary.len()]).unwrap();
        assert!(check().unwrap_err().to_string().contains("roundhouse-worker.exe"));
    }
}
