use std::fs::{self, File};
use std::path::Path;

use anyhow::{Context as _, ensure};
use distributions::{DownloadFormat, Plan, Target};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};

use crate::release::feed::{assets_of, file_name, full_of, of_version, parse_version, text};

#[derive(Serialize, Deserialize)]
pub(super) struct Sizes {
    pub(super) version: String,
    pub(super) target: String,
    pub(super) files: Vec<PackageSize>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct PackageSize {
    pub(super) kind: String,
    file: String,
    pub(super) download_bytes: u64,
    pub(super) installed_bytes: Option<u64>,
}

pub(crate) fn sizes(work: &Path, target: Target, version: &str, providers: bool) -> anyhow::Result<()> {
    let sizes = measure(&work.join("releases"), target, version, providers)?;
    println!("{}", serde_json::to_string(&sizes)?);
    Ok(())
}

pub(super) fn measure(dir: &Path, target: Target, version: &str, providers: bool) -> anyhow::Result<Sizes> {
    parse_version(version)?;
    let plan = target.plan(version);
    let mut files = Vec::new();
    if providers {
        ensure!(!plan.providers.is_empty(), "no providers for {}", target.name());
        for provider in plan.providers {
            files.push(archive(dir, provider.name, &provider.archive.file)?);
        }
    } else {
        desktop(&plan, dir, &mut files)?;
        if let Some(hub) = plan.hub {
            files.push(archive(dir, "Hub", &hub.archive.file)?);
        }
        if let Some(worker) = plan.worker {
            files.push(archive(dir, "Worker", &worker.file)?);
        }
    }
    Ok(Sizes { version: version.into(), target: target.name().into(), files })
}

fn desktop(plan: &Plan<'_>, dir: &Path, files: &mut Vec<PackageSize>) -> anyhow::Result<()> {
    for download in &plan.desktop.downloads {
        let file = &download.file;
        let path = dir.join(file);
        let (kind, installed) = match download.format {
            DownloadFormat::Portable => ("Portable", Some(portable(&path)?)),
            DownloadFormat::AppImage => ("AppImage", Some(fs::metadata(&path)?.len())),
            DownloadFormat::Setup => ("Setup", None),
        };
        files.push(download_size(dir, kind, file, installed)?);
    }
    // The same folder can hold the previous full package that Velopack used to make the delta.
    let assets = assets_of(&fs::read(dir.join(&plan.desktop.feed))?)?;
    ensure!(full_of(&assets, plan.version)?.len() == 1, "expected one full package for {}", plan.version);
    for asset in of_version(&assets, plan.version)? {
        let kind = match text(asset, "Type")? {
            "Full" => "Full update",
            "Delta" => "Delta",
            other => anyhow::bail!("unknown update type {other}"),
        };
        let file = file_name(asset)?;
        ensure!(Path::new(file).file_name().is_some_and(|f| f == file), "unexpected package {file}");
        files.push(download_size(dir, kind, file, None)?);
    }
    Ok(())
}

fn download_size(dir: &Path, kind: &str, file: &str, installed_bytes: Option<u64>) -> anyhow::Result<PackageSize> {
    let download_bytes = fs::metadata(dir.join(file)).with_context(|| format!("reading {file}"))?.len();
    Ok(PackageSize { kind: kind.into(), file: file.into(), download_bytes, installed_bytes })
}

fn portable(path: &Path) -> anyhow::Result<u64> {
    let mut zip = zip::ZipArchive::new(File::open(path)?)?;
    let mut bytes = 0;
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index)?;
        // ditto restores these as Mac metadata, not files in the installed app.
        if entry.is_file() && !entry.name().starts_with("__MACOSX/") {
            bytes += entry.size();
        }
    }
    Ok(bytes)
}

fn archive(dir: &Path, kind: &str, file: &str) -> anyhow::Result<PackageSize> {
    let mut tar = tar::Archive::new(GzDecoder::new(File::open(dir.join(file))?));
    let mut bytes = 0;
    for entry in tar.entries()? {
        let entry = entry?;
        if entry.header().entry_type().is_file() {
            bytes += entry.size();
        }
    }
    download_size(dir, kind, file, Some(bytes))
}
