mod schedule;
#[cfg(test)]
mod tests;

pub(super) use schedule::Compressing;
pub use schedule::QUIET_BEFORE_COMPRESSING;
