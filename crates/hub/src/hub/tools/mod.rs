//! The hub authenticates the calling session against its worker before dispatching tools.
mod mcp;
mod reads;

#[cfg(test)]
mod browser_tests;
#[cfg(test)]
mod project_tests;
#[cfg(test)]
mod tests;

mod configuring;
mod project;
mod public_address;

pub(super) use mcp::answer;
