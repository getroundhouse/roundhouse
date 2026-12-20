#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use crate::{Provider, ProviderError};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod v2_tests;

mod inventory;
mod machines;
mod requests;
pub use machines::serve_v2;
pub use requests::{MakeProvider, serve};
