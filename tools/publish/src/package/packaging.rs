use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, ensure};
use clap::Args;
use distributions::{Plan, System, Target};

use super::signing::Signing;
use super::{archive, desktop, linux, mac, providers, windows};
use crate::build::{self, Stamp};
use crate::program::copy;

#[derive(Args)]
pub(crate) struct Package {
    /// Platform to package, such as linux-arm64. Defaults to this machine.
    #[arg(long, value_parser = crate::cli::target_named)]
    target: Option<Target>,
    /// Directory of programs from a clean build on the target machine.
    #[arg(long, conflicts_with = "allow_dirty")]
    prebuilt: Option<PathBuf>,
    /// Package the independent providers from this directory.
    #[arg(long, conflicts_with_all = ["allow_dirty", "prebuilt"])]
    providers: Option<PathBuf>,
    /// Build and package local changes together.
    #[arg(long)]
    allow_dirty: bool,
    /// Keep the previous full package here for a delta. Defaults to a fresh directory under target.
    #[arg(long)]
    out: Option<PathBuf>,
    #[command(flatten)]
    signing: Signing,
}

impl Package {
    pub(crate) fn run(self) -> anyhow::Result<()> {
        let target = self.target.map_or_else(build::native, Ok)?;
        let system = target.system();
        ensure!(
            match system {
                System::Mac => cfg!(target_os = "macos"),
                System::Linux => cfg!(target_os = "linux"),
                System::Windows => cfg!(unix),
            },
            "can't package {} on this machine",
            target.name()
        );
        let stamp = Stamp::read(self.allow_dirty)?;
        let plan = target.plan(&stamp.version);
        if self.providers.is_none() {
            self.signing.validate(plan.desktop.signing)?;
            ensure!(
                self.prebuilt.is_some() || target == build::native()?,
                "use --prebuilt with a build from {}",
                target.name()
            );
        }
        let out = match self.out {
            Some(path) => std::path::absolute(path)?,
            None => default_output(target, self.providers.is_none())?,
        };
        fs::create_dir_all(out.join("releases"))?;
        if let Some(built) = self.providers {
            providers::package(&plan, &built, &out, &self.signing)?;
        } else {
            let scratch = tempfile::tempdir()?;
            let job = Job { plan, build: &stamp.build, staging: scratch.path(), out: &out, signing: &self.signing };
            desktop::prepare(&job)?;
            let source = if let Some(path) = self.prebuilt {
                path
            } else {
                let path = scratch.path().join("built");
                build::build(&stamp, &path, false)?;
                path
            };
            job.package(&source)?;
        }
        println!("Packaged {} for {} in {}", stamp.build, target.name(), out.display());
        Ok(())
    }
}

fn default_output(target: Target, fresh: bool) -> anyhow::Result<PathBuf> {
    let root = build::target_directory()?;
    let folder = match target.system() {
        System::Mac => "package".to_owned(),
        System::Linux | System::Windows => format!("package-{}", target.name().replace("win-", "windows-")),
    };
    let out = root.join(folder);
    if fresh && out.join("releases").exists() {
        fs::remove_dir_all(out.join("releases"))?;
    }
    Ok(out)
}

pub(super) struct Job<'a> {
    pub(super) plan: Plan<'a>,
    pub(super) build: &'a str,
    pub(super) staging: &'a Path,
    pub(super) out: &'a Path,
    pub(super) signing: &'a Signing,
}

impl Job<'_> {
    /// What Velopack packs. It takes a Mac's app as it is, and makes the others from the folder of programs.
    pub(super) fn packed(&self) -> PathBuf {
        self.staging.join(if self.plan.target.system() == System::Mac { "Roundhouse.app" } else { "bins" })
    }

    pub(super) fn bins(&self) -> PathBuf {
        let packed = self.packed();
        if self.plan.target.system() == System::Mac { packed.join(self.plan.desktop.program_directory) } else { packed }
    }

    /// macOS takes a file beside a Mac's programs for one of them, and keeps its signature in extended attributes. An
    /// update doesn't carry those.
    fn notices(&self) -> PathBuf {
        if self.plan.target.system() == System::Mac { self.packed().join(mac::RESOURCES) } else { self.bins() }
    }

    pub(super) fn releases(&self) -> PathBuf {
        self.out.join("releases")
    }

    fn package(&self, source: &Path) -> anyhow::Result<()> {
        let target = self.plan.target;
        let bins = self.bins();
        fs::create_dir_all(&bins)?;
        for program in &self.plan.desktop.contents.programs {
            let input = source.join(&program.built_name);
            check_stamp(&input, self.build)?;
            let dest = bins.join(&program.path);
            fs::create_dir_all(dest.parent().context("missing program directory")?)?;
            copy(&input, &dest)?;
            if target.system() != System::Windows {
                archive::executable(&dest)?;
            }
        }
        let notices = self.notices();
        fs::create_dir_all(&notices)?;
        for notice in distributions::NOTICES {
            copy(&Path::new("tools/package").join(notice), &notices.join(notice))?;
        }
        match target.system() {
            System::Mac => mac::stage(self, source)?,
            System::Linux => linux::stage(self)?,
            System::Windows => windows::stage(self)?,
        }
        let full = desktop::pack(self)?;
        match target.system() {
            System::Mac => mac::check(self, &full)?,
            System::Windows => windows::check(self, &full, source)?,
            System::Linux => linux::check(self, &full)?,
        }
        Ok(())
    }
}

pub(super) fn check_stamp(path: &Path, build: &str) -> anyhow::Result<()> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    // Cross-packagers can't run --version. A dirty stamp contains the clean version as a prefix.
    let matches = memchr::memmem::find_iter(&bytes, build.as_bytes())
        .any(|at| !bytes[at + build.len()..].starts_with(b"-dirty-"));
    ensure!(matches, "{} isn't build {build}", path.display());
    Ok(())
}
