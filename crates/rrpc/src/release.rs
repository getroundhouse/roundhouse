use std::time::Duration;

use crate::Cursor;

// A release is one small, repeatable receipt exchange.
const RELEASE: Duration = Duration::from_secs(5);

#[crate::service]
pub trait Retention {
    /// Authorize the designated consumer and check the generation on every release.
    #[rpc(timeout=RELEASE,retry=safe)]
    fn release(cursor: Cursor) -> Command<Cursor>;
}
