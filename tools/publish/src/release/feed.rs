//! A feed's packages, as vpk writes them and as a release adds to them, and the files they describe.

use std::fs;
use std::path::Path;

use anyhow::Context as _;
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, SHA256, digest};
use serde_json::{Value, json};

/// On a release's full package in the feed, as `{"oldest": 3, "newest": 4}`. Velopack ignores fields it doesn't know.
pub(crate) const WORKER_VERSIONS: &str = "WorkerVersions";
/// On a release's full package in the feed, the oldest release it updates from, as `"0.1.300"`, since its hub can't
/// migrate an older one's database.
pub(crate) const UPDATES_FROM: &str = "UpdatesFrom";
/// On a release's full package in the feed, the hub's archive, described as the feed describes a package. The feed's
/// signature covers it, so a hub can check what it downloads.
pub(crate) const HUB: &str = "Hub";
pub(crate) const WORKER: &str = "Worker";
/// The signed build manifest behind a full package.
pub(crate) const BUILD: &str = "Build";

/// A release's version as three numbers, which order as releases do.
pub(crate) type Order = [u64; 3];

pub(crate) fn parse_version(version: &str) -> anyhow::Result<Order> {
    let number =
        |part: &str| part.bytes().all(|digit| digit.is_ascii_digit()).then(|| part.parse::<u64>().ok()).flatten();
    let parts: Vec<Option<u64>> = version.split('.').map(number).collect();
    match parts.as_slice() {
        [Some(major), Some(minor), Some(patch)] => Ok([*major, *minor, *patch]),
        _ => anyhow::bail!("{version} isn't a version this publishes, which is three numbers"),
    }
}

/// A feed's packages, in its order.
pub(crate) fn assets_of(feed: &[u8]) -> anyhow::Result<Vec<Value>> {
    match serde_json::from_slice::<Value>(feed).context("reading a feed, which isn't JSON")?.get("Assets") {
        Some(Value::Array(assets)) => Ok(assets.clone()),
        _ => anyhow::bail!("a feed lists its packages as Assets, and this one has none"),
    }
}

#[cfg(test)]
pub(crate) fn feed_of(assets: Vec<Value>) -> anyhow::Result<Vec<u8>> {
    compact(&Value::Object([("Assets".to_owned(), Value::Array(assets))].into_iter().collect()))
}

/// With nothing between its parts, as a feed is published, and each object's fields in the order they were read or
/// added. vpk writes fields this tool doesn't know, so a release the feed keeps is written back as it was read.
pub(crate) fn compact(written: &Value) -> anyhow::Result<Vec<u8>> {
    serde_json::to_vec(written).context("writing JSON")
}

/// A field every package has, as text.
pub(crate) fn text<'a>(asset: &'a Value, field: &str) -> anyhow::Result<&'a str> {
    asset.get(field).and_then(Value::as_str).with_context(|| format!("something the feed lists has no {field}"))
}

pub(crate) fn version_of(asset: &Value) -> anyhow::Result<&str> {
    text(asset, "Version")
}

pub(crate) fn order_of(asset: &Value) -> anyhow::Result<Order> {
    parse_version(version_of(asset)?)
}

pub(crate) fn file_name(file: &Value) -> anyhow::Result<&str> {
    text(file, "FileName")
}

/// How long the feed says a file is.
pub(crate) fn size_of(file: &Value) -> anyhow::Result<u64> {
    file.get("Size").and_then(Value::as_u64).context("something the feed lists has no Size")
}

/// Whether it's a release's whole package, not a delta from the release before.
pub(crate) fn is_full(asset: &Value) -> anyhow::Result<bool> {
    Ok(text(asset, "Type")? == "Full")
}

/// The newest release among `assets`, and `None` for no packages.
pub(crate) fn newest_of(assets: &[Value]) -> anyhow::Result<Option<Order>> {
    let mut newest = None;
    for asset in assets {
        newest = newest.max(Some(order_of(asset)?));
    }
    Ok(newest)
}

/// The full package of the newest release that has one.
pub(crate) fn newest_full(assets: &[Value]) -> anyhow::Result<Option<&Value>> {
    let mut newest: Option<(Order, &Value)> = None;
    for asset in assets {
        let order = order_of(asset)?;
        if is_full(asset)? && newest.is_none_or(|(kept, _)| order > kept) {
            newest = Some((order, asset));
        }
    }
    Ok(newest.map(|(_, asset)| asset))
}

/// The packages the feed lists for `version`.
pub(crate) fn of_version<'a>(assets: &'a [Value], version: &str) -> anyhow::Result<Vec<&'a Value>> {
    let mut listed = Vec::new();
    for asset in assets {
        if version_of(asset)? == version {
            listed.push(asset);
        }
    }
    Ok(listed)
}

/// The full packages the feed lists for `version`.
pub(crate) fn full_of<'a>(assets: &'a [Value], version: &str) -> anyhow::Result<Vec<&'a Value>> {
    let mut fulls = Vec::new();
    for asset in of_version(assets, version)? {
        if is_full(asset)? {
            fulls.push(asset);
        }
    }
    Ok(fulls)
}

/// Older releases may list just the package or the package and hub.
pub(crate) fn archives_of(asset: &Value) -> impl Iterator<Item = (&str, &Value)> {
    [HUB, WORKER].into_iter().filter_map(|kind| Some((kind, asset.get(kind)?)))
}

#[cfg(test)]
pub(crate) fn files_of(asset: &Value) -> Vec<&Value> {
    std::iter::once(asset).chain(archives_of(asset).map(|(_, file)| file)).collect()
}

/// In capitals, as vpk writes a checksum.
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    let digits = |byte: &u8| [DIGITS[usize::from(byte >> 4)], DIGITS[usize::from(byte & 15)]];
    bytes.iter().flat_map(digits).map(char::from).collect()
}

pub(crate) fn sha256(data: &[u8]) -> String {
    hex(digest(&SHA256, data).as_ref())
}

/// A file as the feed describes a package: its name, size and checksums, the checksums in capitals as vpk writes
/// them.
pub(crate) fn described(path: &Path) -> anyhow::Result<Value> {
    let reading = || format!("reading {}", path.display());
    let name = path.file_name().and_then(|name| name.to_str());
    let name = name.with_context(|| format!("{} has no name to publish it under", path.display()))?;
    let data = fs::read(path).with_context(reading)?;
    Ok(json!({
        "FileName": name,
        "Size": data.len(),
        "SHA1": hex(digest(&SHA1_FOR_LEGACY_USE_ONLY, &data).as_ref()),
        "SHA256": sha256(&data),
    }))
}

/// Whether the file at `path` is the one `file` describes, by its size and both checksums.
pub(crate) fn file_matches(path: &Path, file: &Value) -> anyhow::Result<bool> {
    let size = fs::metadata(path).ok().filter(fs::Metadata::is_file).map(|held| held.len());
    if size.is_none() || size != size_of(file).ok() {
        return Ok(false);
    }
    matches_bytes(&fs::read(path).with_context(|| format!("reading {}", path.display()))?, file)
}

pub(crate) fn matches_bytes(data: &[u8], file: &Value) -> anyhow::Result<bool> {
    if u64::try_from(data.len())? != size_of(file)? {
        return Ok(false);
    }
    let matches = |field, algorithm| {
        text(file, field).is_ok_and(|said| said.eq_ignore_ascii_case(&hex(digest(algorithm, data).as_ref())))
    };
    Ok(matches("SHA1", &SHA1_FOR_LEGACY_USE_ONLY) && matches("SHA256", &SHA256))
}
