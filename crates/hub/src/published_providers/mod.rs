//! The providers releases publish for this hub's platform, as `docs/decisions/providers-are-published-apart.md` says. A
//! provider named in a hub's configuration follows the hub's update channel. The hub checks on each launch and
//! keeps a newer compatible program even when the selected channel is behind.

mod channel;
mod keeping;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use channel::ProviderChannel;
pub(crate) use keeping::PublishedProviders;
