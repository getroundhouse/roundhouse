//! Protocol 5, which a worker of an older build speaks until the hub replaces it, once its workspace is idle. Until
//! then, a change can't take away a form a worker of protocol 5 reads or sends.
//!
//! Goes at worker protocol 7: a hub of 7 speaks 6 and 7.

pub const VERSION: u32 = 5;
