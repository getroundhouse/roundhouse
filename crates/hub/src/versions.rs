//! Each protocol's versions this hub speaks, as `docs/principles/versions.md` says.

use protocol::provider::PROVIDER_PROTOCOL_VERSION;
use protocol::versions::Versions;

pub(crate) const CLIENTS: Versions = protocol::client::HUB_SPEAKS;
pub(crate) const WORKERS: Versions = protocol::worker::HUB_SPEAKS;
pub(crate) const PROVIDERS: Versions = Versions::only(PROVIDER_PROTOCOL_VERSION);
