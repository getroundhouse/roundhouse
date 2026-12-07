#[cfg(test)]
mod tests;

mod patched;

pub(crate) use patched::patch;
#[cfg(test)]
use patched::patch_read_by;
