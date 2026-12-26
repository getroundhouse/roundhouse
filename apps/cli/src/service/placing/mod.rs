mod placed;
#[cfg(test)]
mod tests;

pub(super) use placed::check_build;
pub(crate) use placed::place;
#[cfg(unix)]
pub(super) use placed::place_folder;
