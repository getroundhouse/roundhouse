#[cfg(test)]
use crate::{Provider, ProviderError};
#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
mod tests;

mod requests;
pub use requests::{MakeProvider, serve};
