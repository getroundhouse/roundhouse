use crate::ClientError;
use crate::client::NO_RESPONSE;

/// Worded to follow "Couldn't …: ". A refusal's own message is meant for a person, so it's said as it is.
pub fn reason(e: &ClientError) -> String {
    if e.is_unsupported() {
        return "this hub can't do that until it's updated".to_string();
    }
    if e.no_response() {
        return NO_RESPONSE.to_string();
    }
    e.to_string()
}

/// `what` is what the person asked for, such as "rename the workspace". Without a response, it may still have happened,
/// so this doesn't say it failed.
pub fn couldnt(what: &str, e: &ClientError) -> String {
    if e.no_response() {
        return format!("Tried to {what}, but {NO_RESPONSE}.");
    }
    couldnt_because(what, &reason(e))
}

/// `why` is worded as [`reason`] words one.
pub fn couldnt_because(what: &str, why: &str) -> String {
    format!("Couldn't {what}: {why}")
}

pub fn gone(thing: &str) -> String {
    format!("The hub no longer has this {thing}.")
}

#[cfg(test)]
mod tests {
    use protocol::client::{ApiError, ErrorCode};

    use super::*;

    fn refused(code: ErrorCode) -> ClientError {
        ClientError::Api(ApiError::new(code, "no such account"))
    }

    #[test]
    fn only_a_refusal_is_said_to_have_failed_and_a_hub_too_old_is_said_to_need_updating() {
        let said = |e: ClientError| couldnt("disconnect it", &e);

        for too_old in [refused(ErrorCode::Unsupported), rrpc::Error::Unsupported.into()] {
            assert_eq!(said(too_old), "Couldn't disconnect it: this hub can't do that until it's updated");
        }
        assert_eq!(said(refused(ErrorCode::NotFound)), "Couldn't disconnect it: no such account");
        assert_eq!(said(rrpc::Error::TooLarge.into()), "Couldn't disconnect it: message exceeds the size limit");
        for unanswered in [
            rrpc::Error::Timeout.into(),
            rrpc::Error::Disconnected.into(),
            std::io::Error::from(std::io::ErrorKind::ConnectionReset).into(),
        ] {
            assert_eq!(reason(&unanswered), "the hub didn't respond");
            assert_eq!(said(unanswered), "Tried to disconnect it, but the hub didn't respond.");
        }
    }

    #[test]
    fn what_the_hub_no_longer_has_is_named() {
        assert_eq!(gone("app"), "The hub no longer has this app.");
    }
}
