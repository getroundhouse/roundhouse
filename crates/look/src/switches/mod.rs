#[cfg(test)]
mod tests;

mod kinds;
mod switch;
pub use kinds::SwitchKind;
pub use switch::{Switch, switch};
