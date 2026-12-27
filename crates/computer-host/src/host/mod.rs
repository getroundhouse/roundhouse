//! What one hub can ask of this computer.

mod allowing;
mod answering;
#[cfg(test)]
mod tests;

pub use allowing::Host;
