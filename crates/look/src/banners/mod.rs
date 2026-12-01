#[cfg(test)]
mod tests;

mod banner;
mod kinds;
pub use banner::{Banner, banner};
pub use kinds::BannerKind;
