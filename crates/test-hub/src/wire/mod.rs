//! In-memory client wire proxy sitting between [`crate::pipe::byte_pipe`] and `hub::serve_stream`: records requests,
//! tracks active subscriptions, and injects transport-level holds, hang-ups, and fault responses.

mod handles;
mod proxy;
mod rules;
mod workspace_list;

pub use handles::{Asked, Following, HangsUp, HeldList, SUBMIT};
pub(crate) use proxy::{CLIENT_KEY, CLIENT_NAME, serve};
pub use rules::{WireAction, WireRule, WireRules};
