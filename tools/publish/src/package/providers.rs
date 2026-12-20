use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, ensure};
use distributions::{Plan, System};

use super::packaging::check_stamp;
use super::signing::Signing;
use super::{archive, linux, mac};
use crate::built;
use crate::program::{copy, output};

/// The build supplied the protocol versions on the machine the providers run on. Cross-packagers can't run them.
pub(super) fn package(plan: &Plan<'_>, source: &Path, out: &Path, signing: &Signing) -> anyhow::Result<()> {
    ensure!(!plan.providers.is_empty(), "no providers for {}", plan.target.name());
    let list = source.join("providers.json");
    let built = built::read(&list)?;
    ensure!(plan.providers.len() == built.len(), "unexpected providers for {}", plan.target.name());
    let temp = tempfile::tempdir()?;
    for provider in &plan.providers {
        signing.validate(provider.archive.signing)?;
        let description =
            built.iter().find(|p| p.name == provider.name).with_context(|| format!("missing {}", provider.name))?;
        let binary = &provider.archive.contents.single_program()?.built_name;
        let program = temp.path().join(binary);
        copy(&source.join(binary), &program)?;
        archive::executable(&program)?;
        check_stamp(&program, plan.version)?;
        match plan.target.system() {
            System::Linux => linux::check_runs(&program, plan.target)?,
            System::Mac => {
                mac::arm64(&program)?;
                signing.provider(&program)?;
                let said: built::Built = serde_json::from_slice(&output(Command::new(&program).arg("describe"))?)?;
                ensure!(&said == description, "{} disagrees with providers.json", provider.name);
            }
            System::Windows => anyhow::bail!("no providers for Windows"),
        }
        archive::single(&provider.archive, &program, &out.join("releases"))?;
    }
    copy(&list, &out.join("providers.json"))
}
