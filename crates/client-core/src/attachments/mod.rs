#[cfg(test)]
use protocol::attachment::{MAX_FILE_BYTES, MediaType};

#[cfg(test)]
mod tests;

mod sending;
pub use sending::{FileToSend, NotAttached};
