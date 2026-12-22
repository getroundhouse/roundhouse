//! A feed signed with a throwaway key, as `roundhouse-publish release merge --channel edge --sign` signs the real one.
//! The tests in `tools/publish` check it too, so the two sides agree on its form.

use crate::UpdateFeedKey;

pub const FEED: &[u8] = include_bytes!("../fixture/releases.macos-arm64.json");
pub const SIGNATURE: &[u8] = include_bytes!("../fixture/releases.macos-arm64.json.sig");
/// A list of providers signed with the same key, as the tests of `tools/publish` write one.
pub const PROVIDERS: &[u8] = include_bytes!("../fixture/providers.macos-arm64.json");
pub const PROVIDERS_SIGNATURE: &[u8] = include_bytes!("../fixture/providers.macos-arm64.json.sig");
pub const KEY: UpdateFeedKey = UpdateFeedKey::from_base64(include_str!("../fixture/throwaway-key.pub").trim_ascii());
