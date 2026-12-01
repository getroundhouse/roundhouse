//! Protocol 5, which a worker of an older build speaks until the hub replaces it, once its workspace is idle. It goes
//! with the next break, as `docs/principles/versions.md` says.
//!
//! Until then, a change can't take away a form a worker of protocol 5 reads or sends.

pub const VERSION: u32 = 5;
