#[cfg(test)]
mod tests;

mod switches;
pub(crate) use switches::SwitchEdit;
mod settings_row;
pub(super) use settings_row::hub_settings;
