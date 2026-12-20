use protocol::client::ErrorCode;

use crate::ClientError;

/// Worded to follow "Couldn't …: ". A refusal's own message is meant for a person, so it's said as it is.
pub fn reason(e: &ClientError) -> String {
    let ClientError::Api(api) = e else { return e.to_string() };
    match api.code {
        ErrorCode::Unsupported => "this hub can't do that until it's updated".to_string(),
        ErrorCode::Unauthorized
        | ErrorCode::InvalidRequest
        | ErrorCode::VersionMismatch
        | ErrorCode::NeedsForce
        | ErrorCode::NameTaken
        | ErrorCode::NotFound
        | ErrorCode::Conflict
        | ErrorCode::Worker
        | ErrorCode::Unavailable
        | ErrorCode::Internal
        | ErrorCode::Unknown => api.message.clone(),
    }
}

pub fn account_choice(what: &str, e: &ClientError) -> String {
    if let ClientError::Api(api) = e
        && matches!(
            api.code,
            ErrorCode::InvalidRequest | ErrorCode::Conflict | ErrorCode::NotFound | ErrorCode::Unsupported
        )
    {
        return couldnt(what, e);
    }
    "Couldn't confirm the change. Check the current setting before trying again.".into()
}

pub fn couldnt(what: &str, e: &ClientError) -> String {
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
    use protocol::client::ApiError;

    use super::*;

    fn refused(code: ErrorCode) -> ClientError {
        ClientError::Api(ApiError::new(code, "no such account"))
    }

    #[test]
    fn a_hub_too_old_is_said_to_need_updating_any_other_refusal_is_its_own_message_and_a_failure_on_the_way_is_said() {
        let said = |e: ClientError| couldnt("disconnect it", &e);

        assert_eq!(
            said(refused(ErrorCode::Unsupported)),
            "Couldn't disconnect it: this hub can't do that until it's updated"
        );
        assert_eq!(said(refused(ErrorCode::NotFound)), "Couldn't disconnect it: no such account");
        assert_eq!(said(ClientError::Disconnected), "Couldn't disconnect it: the connection to the hub was lost");
    }

    #[test]
    fn what_the_hub_no_longer_has_is_named() {
        assert_eq!(gone("app"), "The hub no longer has this app.");
    }
}
