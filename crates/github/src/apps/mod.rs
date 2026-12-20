#[cfg(any(test, feature = "testing"))]
pub(crate) use key::Claims;
#[cfg(test)]
mod tests;

mod installations;
pub use installations::{Installation, Minted};
mod key;
pub use key::GithubAppKey;
mod made;
pub use made::MadeApp;
mod manifest;
pub use manifest::manifest;
