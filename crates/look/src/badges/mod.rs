#[cfg(test)]
mod tests;

mod badge;
mod kinds;
mod label;
pub(crate) use badge::HEIGHT;
pub use badge::{Badge, badge};
pub use kinds::BadgeKind;
pub use label::{Label, label};
