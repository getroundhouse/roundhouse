//! Stand-ins for Velopack and the native packagers, shared by rehearsals and publisher tests.

use std::fs;
use std::path::Path;

use distributions::Target;
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use serde_json::{Value, json};
use update_feed::UpdateFeedKey;

use super::Run;
use super::feed::{assets_of, described, feed_of, newest_full};
use crate::signed::write;

pub(super) fn signer() -> anyhow::Result<Ed25519KeyPair> {
    let der = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| anyhow::anyhow!("couldn't generate a throwaway signing key"))?;
    Ed25519KeyPair::from_pkcs8(der.as_ref()).map_err(|_| anyhow::anyhow!("couldn't read the throwaway signing key"))
}

pub(super) fn public(pair: &Ed25519KeyPair) -> anyhow::Result<UpdateFeedKey> {
    Ok(UpdateFeedKey(pair.public_key().as_ref().try_into()?))
}

pub(super) fn package_name(target: Target, version: &str, kind: &str) -> String {
    format!("Roundhouse-{version}-{}-{}.nupkg", target.name(), kind.to_lowercase())
}

pub(super) fn asset(path: &Path, version: &str, kind: &str, content: &str) -> anyhow::Result<Value> {
    write(path, content.as_bytes())?;
    let file = described(path)?;
    // Match Velopack's field order. The Linux installer finds each package by its opening PackageId.
    Ok(json!({
        "PackageId": "Roundhouse",
        "Version": version,
        "Type": kind,
        "FileName": file["FileName"],
        "SHA1": file["SHA1"],
        "SHA256": file["SHA256"],
        "Size": file["Size"],
    }))
}

pub(super) fn pack(run: &Run, version: &str, made_by: u32) -> anyhow::Result<()> {
    let releases = run.releases();
    let plan = run.plan(version);
    let feed = releases.join(&plan.desktop.feed);
    let mut assets = if feed.try_exists()? { assets_of(&fs::read(&feed)?)? } else { Vec::new() };
    let kinds = if newest_full(&assets)?.is_some() { 2 } else { 1 };
    for kind in ["Full", "Delta"].into_iter().take(kinds) {
        let name = package_name(run.target, version, kind);
        let content = format!("{} {version} of run {made_by}", kind.to_lowercase());
        assets.push(asset(&releases.join(name), version, kind, &content)?);
    }
    for item in plan.desktop.downloads {
        let download = item.file;
        write(&releases.join(&download), format!("{download} {version}").as_bytes())?;
    }
    if let Some(hub) = plan.hub {
        write(&releases.join(hub.archive.file), format!("hub {version} of run {made_by}").as_bytes())?;
    }
    if let Some(worker) = plan.worker {
        write(&releases.join(worker.file), b"worker")?;
    }
    write(&feed, &feed_of(assets)?)
}
