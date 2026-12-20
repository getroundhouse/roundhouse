//! Sign in with `ChatGPT` for open-source apps. Only this public client uses a registration issued in the browser
//! callback. Each registration belongs to one user and workspace even when several share an email address.

mod authorization;
pub use authorization::{Pending, Registration};
mod identity;
mod models;
pub use models::{ModelError, models};
mod session;
pub use session::{Error, Session};
#[cfg(test)]
mod tests;
