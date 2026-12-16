use protocol::client::{ApiError, ErrorCode};
use rrpc::Error;

use super::ClientError;

impl From<Error> for ClientError {
    fn from(error: Error) -> Self {
        let code = match error {
            Error::Unauthorized => ErrorCode::Unauthorized,
            Error::Conflict => ErrorCode::Conflict,
            Error::TooLarge => ErrorCode::InvalidRequest,
            Error::Unsupported | Error::Incompatible => ErrorCode::Unsupported,
            Error::Timeout => return ClientError::Io(std::io::ErrorKind::TimedOut.into()),
            Error::Disconnected => return ClientError::Disconnected,
            Error::Internal | Error::Malformed => ErrorCode::Internal,
            Error::Overloaded | Error::Unavailable | Error::Expired | Error::Lagged | Error::GenerationLost => {
                ErrorCode::Unavailable
            }
        };
        ApiError::new(code, error.to_string()).into()
    }
}
