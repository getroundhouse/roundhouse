//! A single signed selection carries the manifest reference and the update history consumers need.
//! A check only downloads this document and its detached signature.

use anyhow::ensure;
use distributions::Plan;
use serde_json::{Value, json};

use super::feed::sha256;

pub(crate) fn selection(plan: &Plan<'_>, manifest: &[u8], assets: &[Value]) -> anyhow::Result<Vec<u8>> {
    Ok(serde_json::to_vec(&json!({
        "target": plan.target,
        "version": plan.version,
        "manifest": plan.manifest,
        "sha256": sha256(manifest),
        "Assets": assets,
    }))?)
}

pub(crate) fn check_target(plan: &Plan<'_>, channel: &[u8]) -> anyhow::Result<Value> {
    let fields: Value = serde_json::from_slice(channel)?;
    ensure!(
        fields["target"] == plan.target.name()
            && fields["version"] == plan.version
            && fields["manifest"] == plan.manifest,
        "wrong signed channel selection"
    );
    Ok(fields)
}

pub(crate) fn verify(plan: &Plan<'_>, manifest: &[u8], channel: &[u8]) -> anyhow::Result<()> {
    let fields = check_target(plan, channel)?;
    ensure!(fields["sha256"] == sha256(manifest), "wrong manifest checksum in channel");
    Ok(())
}
