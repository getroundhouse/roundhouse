//! A single signed selection carries the manifest reference and the update history consumers need.
//! A check only downloads this document and its detached signature.

use anyhow::ensure;
use distributions::Plan;
use serde_json::{Value, json};
use update_feed::Channel;

use super::feed::sha256;

/// A direct release has no source channel. CI chooses when to use each supported route.
pub(crate) fn accepts(to: Channel, from: Option<Channel>) -> bool {
    matches!((to, from), (Channel::Edge, None) | (Channel::Stable, Some(Channel::Edge)))
}

pub(crate) fn selection(
    plan: &Plan<'_>,
    manifest: &[u8],
    assets: &[Value],
    from: Option<Channel>,
) -> anyhow::Result<Vec<u8>> {
    ensure!(accepts(plan.channel, from), "unsupported release route");
    let mut fields = json!({
        "channel": plan.channel,
        "target": plan.target,
        "version": plan.version,
        "manifest": plan.manifest,
        "sha256": sha256(manifest),
        "Assets": assets,
    });
    if let Some(source) = from {
        fields["promotedFrom"] = json!(source);
    }
    Ok(serde_json::to_vec(&fields)?)
}

fn checked(plan: &Plan<'_>, channel: &[u8]) -> anyhow::Result<(Value, Option<Channel>)> {
    let fields: Value = serde_json::from_slice(channel)?;
    // Before Stable, the Edge publisher omitted the channel name.
    let matches = match fields.get("channel") {
        Some(name) => name == plan.channel.name(),
        None => plan.channel == Channel::Edge,
    };
    ensure!(
        matches
            && fields["target"] == plan.target.name()
            && fields["version"] == plan.version
            && fields["manifest"] == plan.manifest,
        "wrong signed channel selection"
    );
    let from = fields.get("promotedFrom").map(|name| serde_json::from_value(name.clone())).transpose()?;
    ensure!(accepts(plan.channel, from), "unsupported signed release route");
    Ok((fields, from))
}

pub(crate) fn check_target(plan: &Plan<'_>, channel: &[u8]) -> anyhow::Result<Option<Channel>> {
    Ok(checked(plan, channel)?.1)
}

pub(crate) fn verify(plan: &Plan<'_>, manifest: &[u8], channel: &[u8]) -> anyhow::Result<()> {
    let (fields, _) = checked(plan, channel)?;
    ensure!(fields["sha256"] == sha256(manifest), "wrong manifest checksum in channel");
    Ok(())
}
