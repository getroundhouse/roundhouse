use protocol::client::accounts::ChoiceOutcome;
use protocol::client::github_accounts::ConnectGh;
use protocol::client::projects;
use protocol::client::providers::StorageOutcome;
use protocol::client::titles::RenameOutcome;
use protocol::model::TitleError;

use crate::ClientError;
use crate::client::NO_RESPONSE;

/// What an rRPC call returns when the hub can refuse it.
pub trait Refusal {
    /// Why the hub refused, worded as [`reason`] words it, or `None` if it did what was asked.
    fn refusal(&self) -> Option<String>;
}

impl Refusal for protocol::client::sidebar::EditOutcome {
    fn refusal(&self) -> Option<String> {
        match self {
            Self::Applied | Self::Created { .. } => None,
            Self::MissingSection => Some("The section no longer exists.".into()),
            Self::MissingWorkspace => Some("The workspace no longer exists.".into()),
            Self::InvalidName => Some(format!(
                "Give the section a name of up to {} characters.",
                protocol::model::Title::MOST_TYPED_CHARS
            )),
        }
    }
}

impl Refusal for RenameOutcome {
    fn refusal(&self) -> Option<String> {
        match self {
            Self::Renamed => None,
            Self::Missing => Some("The record no longer exists.".into()),
            Self::EmptyTitle => Some(TitleError::Empty.to_string()),
            Self::TitleTooLong { maximum } => {
                let most = usize::try_from(*maximum).unwrap_or(usize::MAX);
                Some(TitleError::TooLong { most }.to_string())
            }
        }
    }
}

impl Refusal for projects::RenameOutcome {
    fn refusal(&self) -> Option<String> {
        match self {
            Self::Renamed => None,
            Self::ProjectMissing => Some("No such project.".into()),
            Self::EmptyName | Self::ControlCharacter => Some("Give the project a name.".into()),
        }
    }
}

impl Refusal for ChoiceOutcome {
    fn refusal(&self) -> Option<String> {
        match self {
            Self::Saved => None,
            Self::Invalid(why) | Self::Missing(why) | Self::Conflict(why) => Some(why.clone()),
        }
    }
}

impl Refusal for ConnectGh {
    fn refusal(&self) -> Option<String> {
        match self {
            Self::Connected => None,
            Self::Conflict(why) | Self::Invalid(why) | Self::Unavailable(why) => Some(why.clone()),
        }
    }
}

impl Refusal for StorageOutcome {
    /// `Changed` isn't one, since it carries what to save against next.
    fn refusal(&self) -> Option<String> {
        match self {
            Self::Saved(_) | Self::Changed(_) => None,
            Self::Refused(why) => Some(why.clone()),
        }
    }
}

/// The hub's answer, or what to tell the person if it didn't do what they asked. `what` is worded as [`couldnt`] words
/// it.
pub fn worded<T: Refusal>(what: &str, answer: rrpc::Result<T>) -> Result<T, String> {
    let outcome = answer.map_err(|error| couldnt(what, &ClientError::from(error)))?;
    match outcome.refusal() {
        None => Ok(outcome),
        Some(why) => Err(couldnt_because(what, &why)),
    }
}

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

    #[test]
    fn a_refusal_or_an_error_is_worded_and_an_answer_that_did_it_comes_back() {
        let said = |answer| worded("rename the chat", answer);
        assert_eq!(said(Ok(RenameOutcome::Renamed)), Ok(RenameOutcome::Renamed));
        for (answer, why) in [
            (Ok(RenameOutcome::Missing), "Couldn't rename the chat: The record no longer exists."),
            (Ok(RenameOutcome::EmptyTitle), "Couldn't rename the chat: a title can't be empty"),
            (
                Ok(RenameOutcome::TitleTooLong { maximum: 80 }),
                "Couldn't rename the chat: a title can be at most 80 characters",
            ),
            (Err(rrpc::Error::Unsupported), "Couldn't rename the chat: this hub can't do that until it's updated"),
            (Err(rrpc::Error::Timeout), "Tried to rename the chat, but the hub didn't respond."),
        ] {
            assert_eq!(said(answer), Err(why.to_string()));
        }
    }
}
