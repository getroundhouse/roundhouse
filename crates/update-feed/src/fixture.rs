//! A feed signed with a throwaway key, as `tools/package/feed-signature.sh` signs the real one.
//! `tools/package/test_publish.py` checks it too, so the two sides agree on its form.

use crate::UpdateFeedKey;

pub const FEED: &[u8] = include_bytes!("../fixture/releases.macos-arm64.json");
pub const SIGNATURE: &[u8] = include_bytes!("../fixture/releases.macos-arm64.json.sig");
pub const KEY: UpdateFeedKey = UpdateFeedKey::from_base64(include_str!("../fixture/throwaway-key.pub").trim_ascii());
