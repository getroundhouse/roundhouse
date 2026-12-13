//! Settings that list records. The columns belong to the page, and only the controls have a hit target.

mod accounts;
mod builds;
mod record;

pub use accounts::{AccountLayout, account_rows};
pub use builds::{build_rows, image_actions};
