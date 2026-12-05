#[cfg(test)]
mod tests;

mod patched;

pub(crate) use patched::patch;
