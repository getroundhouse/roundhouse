#[cfg(test)]
mod tests;

mod writing;

#[cfg(test)]
use writing::numbered;
pub use writing::write;
