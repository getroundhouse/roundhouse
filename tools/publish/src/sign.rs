//! Sign each file's exact bytes, and verify with the key the app was built with before writing a signature.
//! The job supplies a PKCS#8 PEM key in memory only for the signing step.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context as _, ensure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use update_feed::UpdateFeedKey;

pub(crate) fn sign(files: &[PathBuf], pem: &str, public: UpdateFeedKey) -> anyhow::Result<()> {
    let body = pem
        .trim()
        .split_once("-----BEGIN PRIVATE KEY-----")
        .and_then(|(_, body)| body.strip_suffix("-----END PRIVATE KEY-----"))
        .context("expected a PKCS#8 PEM signing key")?;
    let der = STANDARD.decode(body.split_whitespace().collect::<String>()).ok().context("invalid PEM encoding")?;
    // OpenSSL writes v1 without a public key. Check the derived key explicitly for both v1 and v2.
    let key =
        Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der).map_err(|_| anyhow::anyhow!("expected an Ed25519 key"))?;
    ensure!(key.public_key().as_ref() == public.0, "signing key doesn't match the app's public key");
    for path in files {
        let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let signature = key.sign(&bytes);
        public.verify(&bytes, signature.as_ref())?;
        let mut dest = path.as_os_str().to_owned();
        dest.push(".sig");
        fs::write(&dest, signature.as_ref()).with_context(|| format!("signing {}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use update_feed::fixture;

    use super::*;

    #[test]
    fn the_cli_signs_the_same_bytes_as_openssl_and_refuses_a_mismatched_key() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/update-feed/fixture");
        let pem = fs::read_to_string(source.join("throwaway-key.pem")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let names =
            ["releases.macos-arm64.json", "Roundhouse-0.1.1-macos-arm64-hub.json", "providers.macos-arm64.json"];
        let paths = names.map(|name| {
            let path = dir.path().join(name);
            fs::copy(source.join(name), &path).unwrap();
            path
        });
        assert!(sign(&paths, &pem, UpdateFeedKey([0; 32])).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
        sign(&paths, &pem, fixture::KEY).unwrap();
        for name in names {
            let sig = format!("{name}.sig");
            assert_eq!(fs::read(dir.path().join(&sig)).unwrap(), fs::read(source.join(&sig)).unwrap());
        }
    }
}
