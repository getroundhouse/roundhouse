#[cfg(test)]
mod tests;

mod stream;

pub(super) use stream::{FailedRequests, Stream, message, printed, printed_notice, text_of};
