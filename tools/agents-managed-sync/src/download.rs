use std::fmt::Write as _;
use std::fs::File;
use std::io::Read as _;
use std::ops::ControlFlow;
use std::path::Path;

use agents_managed::{Package, unpacked_digest};
use anyhow::{Result, ensure};
use fetching::{Expected, Fetched, Fetcher, FolderLock};
use protocol::checksum::Sha256;
use protocol::model::AgentKind;
use ring::digest::{Context, SHA256, SHA512};

pub(super) fn codex(fetcher: &Fetcher, url: &str, size: u64, sha256: Sha256) -> Result<Package> {
    ensure!(url.starts_with("https://github.com/openai/codex/releases/download/"), "unexpected release URL {url}");
    eprintln!("Checking {url}");
    let scratch = tempfile::tempdir()?;
    let lock = FolderLock::take(scratch.path())?;
    let archive = Path::new("package.tar.gz");
    let expected = Expected { size_bytes: size, sha256: sha256.bytes() };
    let outcome = fetcher.checked_file(&lock, url, archive, &expected, &mut |_| ControlFlow::Continue(()))?;
    ensure!(outcome == Fetched::Done, "download stopped");
    let tree = scratch.path().join("tree");
    let installed = unpacked_digest(AgentKind::Codex, &scratch.path().join(archive), &tree)?;
    Ok(Package { url: url.to_owned(), size, sha256, installed: Some(installed) })
}

pub(super) fn antigravity(fetcher: &Fetcher, url: String, sha512: &str, windows: bool) -> Result<Package> {
    ensure!(
        url.starts_with("https://storage.googleapis.com/antigravity-public/antigravity-cli/"),
        "unexpected release URL {url}"
    );
    eprintln!("Checking {url}");
    let scratch = tempfile::tempdir()?;
    let path = scratch.path().join("download");
    // Google gives a SHA-512 but no size. Check it before opening the archive or recording a SHA-256.
    let size = fetcher.unverified_file(&url, &path, 512 * 1024 * 1024)?;
    let sha256 = verified_sha256(&path, sha512)?;
    let installed = if windows {
        None
    } else {
        Some(unpacked_digest(AgentKind::Antigravity, &path, &scratch.path().join("tree"))?)
    };
    Ok(Package { url, size, sha256, installed })
}

fn verified_sha256(path: &Path, expected: &str) -> Result<Sha256> {
    let mut sha256 = Context::new(&SHA256);
    let mut sha512 = Context::new(&SHA512);
    let mut input = File::open(path)?;
    let mut buffer = vec![0; 128 * 1024];
    loop {
        let len = input.read(&mut buffer)?;
        if len == 0 {
            break;
        }
        sha256.update(&buffer[..len]);
        sha512.update(&buffer[..len]);
    }
    let mut actual = String::with_capacity(128);
    for byte in sha512.finish().as_ref() {
        write!(actual, "{byte:02x}")?;
    }
    ensure!(actual.eq_ignore_ascii_case(expected), "Antigravity download doesn't match Google's SHA-512");
    let bytes: [u8; 32] = sha256.finish().as_ref().try_into()?;
    Ok(bytes.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_requires_a_match_with_the_publishers_sha512() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let expected = "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
                        2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f";
        std::fs::write(file.path(), b"abc").unwrap();
        assert_eq!(
            verified_sha256(file.path(), expected).unwrap().to_string(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        std::fs::write(file.path(), b"abd").unwrap();
        assert!(verified_sha256(file.path(), expected).is_err());
    }
}
