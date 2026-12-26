//! Seal the helper before its hub. Extract the standalone hub from the portable app after Velopack signs it.

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, ensure};
use distributions::{LAUNCHER, LIBRARY};
use uuid::{Uuid, uuid};

use super::packaging::{Job, check_stamp};
use super::{archive, signing};
use crate::program::{copy, run, text, version};

const HUB: &str = "Roundhouse Hub.app";
const ICON: &str = "AppIcon.icns";
pub(super) const RESOURCES: &str = "Contents/Resources";
/// What Velopack adds to the name of a file that holds where a link points.
const LINK: &str = ".__symlink";
/// Where macOS looks for a job the app registers.
const LAUNCH_AGENT: &str = "Contents/Library/LaunchAgents/dev.getroundhouse.hub-launcher.plist";
/// The desktop app's copy of the launcher is here because macOS can't find one inside the hub's bundle. It would then
/// prompt with the wrong name, as `docs/reference/macos-permissions.md` says.
const LOGIN_ITEMS: &str = "Contents/Library/LoginItems";

/// The load command a Mach-O program keeps its UUID in, and its length.
const LC_UUID: [u8; 8] = [0x1b, 0, 0, 0, 24, 0, 0, 0];

/// Changing it cuts every running worker off from the local network, and asks everyone to allow the hub again.
const LAUNCHER_UUID: Uuid = uuid!("24EDAFFF-395C-34CB-B1E4-2EB7948F7A97");

pub(super) fn stage(job: &Job<'_>, source: &Path) -> anyhow::Result<()> {
    let bins = job.bins();
    let contents = job.packed().join("Contents");
    let hub = bins.join(HUB);
    let launcher = bins.join(LAUNCHER);
    let launcher_app = launcher.ancestors().nth(3).context("the launcher is in no bundle")?.to_path_buf();
    let icon = job.staging.join(ICON);
    let templates = Path::new("tools/package");
    copy(&source.join(LIBRARY), &bins.join(LIBRARY))?;
    run(Command::new("iconutil").args(["-c", "icns", "apps/desktop/icons/working.iconset", "-o"]).arg(&icon))?;
    for bundle in [&contents, &hub.join("Contents"), &launcher_app.join("Contents")] {
        fs::create_dir_all(bundle.join("Resources"))?;
        copy(&icon, &bundle.join("Resources").join(ICON))?;
    }
    for (template, plist) in
        [("Info.plist", contents.join("Info.plist")), ("Hub.Info.plist", hub.join("Contents/Info.plist"))]
    {
        copy(&templates.join(template), &plist)?;
        for (key, value) in [
            ("CFBundleShortVersionString", job.plan.version),
            ("CFBundleVersion", job.plan.version),
            ("CFBundleIconFile", ICON),
        ] {
            run(Command::new("plutil").args(["-replace", key, "-string", value]).arg(&plist))?;
        }
    }
    let agent = job.packed().join(LAUNCH_AGENT);
    for file in [&launcher, &agent] {
        fs::create_dir_all(file.parent().context("a packaged file is in no folder")?)?;
    }
    copy(&templates.join("hub-launcher"), &launcher)?;
    archive::executable(&launcher)?;
    copy(&templates.join("HubLauncher.Info.plist"), &launcher_app.join("Contents/Info.plist"))?;
    copy(&templates.join("HubLauncher.LaunchAgent.plist"), &agent)?;
    // Even an unsigned desktop needs a sealed nested bundle. Velopack signs recursively when given an identity.
    let worker = job.plan.desktop.contents.program("worker-app")?;
    for path in [&bins.join(&worker.path), &launcher_app, &hub] {
        run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(path))?;
    }
    let found = job.packed().join(LOGIN_ITEMS).join(launcher_app.file_name().context("the launcher has no name")?);
    run(Command::new("ditto").arg(&launcher_app).arg(found))
}

/// Signing leaves the UUID as it was, though it changes the file.
pub(super) fn check_launcher(file: &Path) -> anyhow::Result<()> {
    let found = fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let command = [LC_UUID.as_slice(), LAUNCHER_UUID.as_bytes()].concat();
    ensure!(
        memchr::memmem::find(&found, &command).is_some(),
        "{} isn't the launcher every release ships",
        file.display()
    );
    Ok(())
}

fn bundle(path: &Path, expected: &str) -> anyhow::Result<()> {
    let plist = path.join("Contents/Info.plist");
    for key in ["CFBundleShortVersionString", "CFBundleVersion"] {
        let value = text(Command::new("plutil").args(["-extract", key, "raw"]).arg(&plist))?;
        ensure!(value == expected, "{} has {key} {value} instead of {expected}", path.display());
    }
    let icon = text(Command::new("plutil").args(["-extract", "CFBundleIconFile", "raw"]).arg(&plist))?;
    ensure!(path.join("Contents/Resources").join(icon).is_file(), "{} has no icon", path.display());
    Ok(())
}

pub(super) fn arm64(path: &Path) -> anyhow::Result<()> {
    ensure!(text(Command::new("lipo").arg("-archs").arg(path))? == "arm64", "{} isn't arm64", path.display());
    Ok(())
}

fn verify(path: &Path) -> anyhow::Result<()> {
    run(Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(path))
}

fn hub(job: &Job<'_>, bins: &Path) -> anyhow::Result<()> {
    let path = bins.join(HUB);
    bundle(&path, job.plan.version)?;
    verify(&path)?;
    signing::identity(&path, "dev.getroundhouse.hub")?;
    let programs = &job.plan.desktop.contents;
    let worker = bins.join(&programs.program("worker-app")?.path);
    signing::identity(&worker, "dev.getroundhouse.worker")?;
    for package in ["worker-app", "daemon"] {
        let program = programs.program(package)?;
        let file = bins.join(&program.path);
        arm64(&file)?;
        version(&file, program.binary, job.build)?;
    }
    launcher(job, &bins.join(LAUNCHER))?;
    if job.signing.sign.is_some() {
        signing::check(&worker)?;
        signing::check(&path)?;
    }
    Ok(())
}

fn launcher(job: &Job<'_>, file: &Path) -> anyhow::Result<()> {
    signing::identity(file, "dev.getroundhouse.hub-launcher")?;
    arm64(file)?;
    check_launcher(file)?;
    if job.signing.sign.is_some() {
        signing::check(file)?;
    }
    Ok(())
}

fn app(job: &Job<'_>, path: &Path, bins: &Path) -> anyhow::Result<()> {
    bundle(path, job.plan.version)?;
    let contents = &job.plan.desktop.contents;
    for name in &contents.resources {
        ensure!(bins.join(name).is_file(), "missing {name}");
    }
    let agent = path.join(LAUNCH_AGENT);
    let starts = text(Command::new("plutil").args(["-extract", "BundleProgram", "raw"]).arg(agent))?;
    launcher(job, &path.join(starts))?;
    for notice in distributions::NOTICES {
        let shipped = path.join(RESOURCES).join(notice);
        ensure!(fs::read(shipped)? == fs::read(job.packed().join(RESOURCES).join(notice))?, "wrong {notice}");
    }
    for package in ["worker-app", "daemon"] {
        let name = contents.program(package)?.binary;
        ensure!(!bins.join(name).exists(), "unexpected second copy of {name}");
    }
    let desktop = bins.join(&contents.program("desktop")?.path);
    let cli = bins.join(&contents.program("cli")?.path);
    for file in [&desktop, &cli, &bins.join(LIBRARY)] {
        arm64(file)?;
    }
    check_stamp(&desktop, job.build)?;
    version(&cli, "roundhouse", job.build)?;
    hub(job, bins)?;
    if job.signing.sign.is_some() {
        verify(path)?;
        for file in [desktop, cli, bins.join("UpdateMac")] {
            signing::check(&file)?;
        }
        signing::hardened(&bins.join(LIBRARY))?;
    }
    if job.signing.notary_profile.is_some() {
        // Don't print the certificate holder from Gatekeeper's origin line.
        let result = Command::new("spctl").args(["--assess", "--type", "execute", "-vv"]).arg(path).output()?;
        ensure!(
            result.status.success()
                && String::from_utf8_lossy(&result.stderr).lines().any(|l| l == "source=Notarized Developer ID"),
            "Gatekeeper didn't recognize a notarized Developer ID"
        );
        run(Command::new("xcrun").args(["stapler", "validate"]).arg(path))?;
    }
    Ok(())
}

/// Checks the app as the updater unpacks it. The portable zip keeps extended attributes, and this has none.
fn check_update(full: &Path, into: &Path) -> anyhow::Result<()> {
    run(Command::new("unzip").arg("-q").arg(full).arg("lib/app/*").arg("-d").arg(into))?;
    for name in text(Command::new("unzip").arg("-Z1").arg(full))?.lines() {
        if let Some(link) = name.strip_suffix(LINK) {
            let points_at = into.join(name);
            run(Command::new("ln").arg("-s").arg(fs::read_to_string(&points_at)?).arg(into.join(link)))?;
            fs::remove_file(points_at)?;
        }
    }
    verify(&into.join("lib/app"))
}

pub(super) fn check(job: &Job<'_>, full: &Path) -> anyhow::Result<()> {
    let desktop = &job.plan.desktop;
    let portable = job.releases().join(&desktop.downloads.first().context("missing portable zip")?.file);
    let extracted = job.staging.join("portable");
    run(Command::new("ditto").args(["-x", "-k"]).arg(portable).arg(&extracted))?;
    let path = extracted.join("Roundhouse.app");
    let bins = path.join(desktop.program_directory);
    app(job, &path, &bins)?;
    if job.signing.sign.is_some() {
        check_update(full, &job.staging.join("update"))?;
    }
    let archive = &job.plan.hub.as_ref().context("missing Mac hub")?.archive;
    let packed = archive::pack(archive, &bins, &job.releases())?;
    let unpacked = job.staging.join("hub");
    fs::create_dir(&unpacked)?;
    run(Command::new("tar").arg("-xzf").arg(packed).arg("-C").arg(&unpacked))?;
    let cli = &archive.contents.program("cli")?.path;
    for name in [HUB, cli.as_str()] {
        run(Command::new("diff").arg("-r").arg(unpacked.join(name)).arg(bins.join(name)))?;
    }
    hub(job, &unpacked)?;
    if job.signing.sign.is_some() {
        run(Command::new("codesign").args(["--verify", "--strict"]).arg(unpacked.join(cli)))?;
    }
    if job.signing.notary_profile.is_some() {
        for name in [HUB, &archive.contents.program("worker-app")?.path, cli] {
            signing::notarized(&unpacked.join(name))?;
        }
    }
    let dest = job.out.join("Roundhouse.app");
    if dest.exists() {
        fs::remove_dir_all(&dest)?;
    }
    run(Command::new("ditto").arg(path).arg(dest))
}
