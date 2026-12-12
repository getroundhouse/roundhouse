//! Whether a chat may use apps, which its worker asks before each of the `computer` server's calls. Whether it can is
//! found on the machine the worker runs on, as the chat's helper starts there.

use protocol::client::{ApiError, ErrorCode};
use protocol::worker::ComputerAllowed;

use super::super::Hub;

impl Hub {
    /// Only while computer use is on, wherever the chat's workspace is.
    pub(super) fn computer_allowed(&self) -> Result<ComputerAllowed, ApiError> {
        if !self.computer_on() {
            return Err(ApiError::new(ErrorCode::Unavailable, "Computer use is off, so agents can't use apps"));
        }
        Ok(ComputerAllowed {})
    }
}
