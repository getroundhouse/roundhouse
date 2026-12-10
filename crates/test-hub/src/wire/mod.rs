//! In-memory client wire interceptor sitting between [`crate::pipe::byte_pipe`] and `hub::serve_stream`: records
//! requests, tracks subscriptions, and injects deterministic holds, hang-ups, and response overrides without putting
//! any test branches inside `hub`.

mod handles;
mod proxy;
mod rules;

pub use handles::{Asked, Following, HangsUp, HeldList};
pub(crate) use proxy::serve;
pub(crate) use rules::SYNTHETIC_REV;
pub use rules::{WireAction, WireRule, WireRules};
