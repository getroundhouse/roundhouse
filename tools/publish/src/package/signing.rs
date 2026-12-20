//! Only the prebuilt publisher and the platform tools run in jobs holding a signing identity.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::ensure;
use clap::Args;
use distributions::Signing as Policy;
use serde_json::Value;

use crate::program::{capture, run};

#[derive(Args)]
pub(super) struct Signing {
    /// Apple Developer ID or - for an ad hoc signature.
    #[arg(long)]
    pub(super) sign: Option<String>,
    #[arg(long, requires = "sign")]
    keychain: Option<PathBuf>,
    #[arg(long, requires = "sign")]
    pub(super) notary_profile: Option<String>,
}

impl Signing {
    pub(super) fn validate(&self, policy: Policy) -> anyhow::Result<()> {
        if let Some(identity) = &self.sign {
            ensure!(
                matches!(policy, Policy::SignAndNotarizeApp | Policy::SignAndNotarizeProvider),
                "only Mac packages are code signed"
            );
            ensure!(
                !identity.is_empty() && (identity == "-") == self.notary_profile.is_none(),
                "use --notary-profile with Developer ID and omit it for ad hoc signing"
            );
        }
        Ok(())
    }

    pub(super) fn desktop(&self, command: &mut Command) {
        if let Some(identity) = &self.sign {
            command.arg("--signAppIdentity").arg(identity);
        }
        if let Some(path) = &self.keychain {
            command.arg("--keychain").arg(path);
        }
        if let Some(profile) = &self.notary_profile {
            command.arg("--notaryProfile").arg(profile);
        }
    }

    pub(super) fn provider(&self, program: &Path) -> anyhow::Result<()> {
        let Some(identity) = &self.sign else { return Ok(()) };
        let mut sign = Command::new("codesign");
        sign.args(["--force", "--options", "runtime", "--sign", identity]);
        if identity != "-" {
            sign.arg("--timestamp");
        }
        if let Some(keychain) = &self.keychain {
            sign.arg("--keychain").arg(keychain);
        }
        run(sign.arg(program))?;
        if let Some(profile) = &self.notary_profile {
            // Only bundles can have a ticket stapled. A standalone program asks Apple on first run.
            let zip = program.with_extension("zip");
            run(Command::new("ditto").args(["-c", "-k"]).arg(program).arg(&zip))?;
            let notary = |action: &str| {
                let mut command = Command::new("xcrun");
                command.args(["notarytool", action, "--keychain-profile", profile]);
                if let Some(keychain) = &self.keychain {
                    command.arg("--keychain").arg(keychain);
                }
                command
            };
            let reply = capture(notary("submit").arg(&zip).args(["--wait", "--output-format", "json"]))?;
            let said: Value = serde_json::from_slice(&reply.stdout)?;
            // A successful submission can still be rejected.
            if said["status"] != "Accepted" {
                if let Some(id) = said["id"].as_str() {
                    let _ = run(notary("log").arg(id));
                }
                anyhow::bail!("Apple didn't notarize the provider. {said}");
            }
            notarized(program)?;
        }
        run(Command::new("codesign").args(["--verify", "--strict"]).arg(program))?;
        hardened(program)?;
        ensure!(entitlements(program)?.is_empty(), "a provider should have no entitlements");
        Ok(())
    }
}

pub(super) fn notarized(path: &Path) -> anyhow::Result<()> {
    run(Command::new("codesign").args(["--verify", "--strict", "-R=notarized", "--check-notarization"]).arg(path))
}

fn info(path: &Path) -> anyhow::Result<String> {
    let output = capture(Command::new("codesign").args(["-d", "--verbose=1"]).arg(path))?;
    Ok(String::from_utf8(output.stderr)?)
}

pub(super) fn identity(path: &Path, expected: &str) -> anyhow::Result<()> {
    let id = format!("Identifier={expected}");
    ensure!(info(path)?.lines().any(|line| line == id), "{} isn't signed as {expected}", path.display());
    Ok(())
}

pub(super) fn hardened(path: &Path) -> anyhow::Result<()> {
    ensure!(
        info(path)?.lines().any(|line| line.starts_with("CodeDirectory ") && line.contains("runtime")),
        "{} doesn't use the hardened runtime",
        path.display()
    );
    Ok(())
}

fn entitlements(path: &Path) -> anyhow::Result<Vec<u8>> {
    Ok(capture(Command::new("codesign").args(["-d", "--entitlements", "-", "--xml"]).arg(path))?.stdout)
}

pub(super) fn check(path: &Path) -> anyhow::Result<()> {
    hardened(path)?;
    let json = |path: &Path| -> anyhow::Result<Value> {
        let output = capture(Command::new("plutil").args(["-convert", "json", "-o", "-"]).arg(path))?;
        Ok(serde_json::from_slice(&output.stdout)?)
    };
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), entitlements(path)?)?;
    ensure!(
        json(file.path())? == json(Path::new("tools/package/Roundhouse.entitlements"))?,
        "{} has unexpected entitlements",
        path.display()
    );
    Ok(())
}
