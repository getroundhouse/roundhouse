#[cfg(test)]
mod tests;

mod settings_row;
mod switches;
pub use settings_row::Preferences;
pub(super) use settings_row::{allows_asked_in_full_access_on, hub_settings, usage_credit_models};
pub(crate) use switches::Preference;
