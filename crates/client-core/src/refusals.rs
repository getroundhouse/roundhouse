use protocol::client::accounts::ChoiceOutcome;
use protocol::client::github_accounts::ConnectGh;
use protocol::client::projects;
use protocol::client::providers::StorageOutcome;
use protocol::client::titles::RenameOutcome;
use protocol::model::TitleError;
use rrpc::Error;

use crate::ClientError;
use crate::client::NO_RESPONSE;

/// What the screen needs after a command, or the hub's reason for declining it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not describe a command outcome",
    note = "Use () or, when the hub can decline, Result<T, Refusal> where Refusal implements Display.",
    note = "Read saved state through a subscription or refresh the query."
)]
pub trait Outcome {
    type Success;

    fn into_result(self) -> Result<Self::Success, String>;
}

impl Outcome for () {
    type Success = ();

    fn into_result(self) -> Result<(), String> {
        Ok(())
    }
}

impl<T, E: std::fmt::Display> Outcome for Result<T, E> {
    type Success = T;

    fn into_result(self) -> Result<T, String> {
        self.map_err(|why| why.to_string())
    }
}

impl Outcome for protocol::client::sidebar::EditOutcome {
    type Success = Self;

    fn into_result(self) -> Result<Self, String> {
        match self {
            Self::Applied | Self::Created { .. } => Ok(self),
            Self::MissingSection => Err("The section no longer exists.".into()),
            Self::MissingWorkspace => Err("The workspace no longer exists.".into()),
            Self::InvalidName => Err(format!(
                "Give the section a name of up to {} characters.",
                protocol::model::Title::MOST_TYPED_CHARS
            )),
        }
    }
}

impl Outcome for protocol::client::switches::SetOutcome {
    type Success = ();

    fn into_result(self) -> Result<(), String> {
        match self {
            Self::Applied => Ok(()),
            Self::Unavailable => Err("This hub can’t change that setting.".into()),
        }
    }
}

impl Outcome for RenameOutcome {
    type Success = ();

    fn into_result(self) -> Result<(), String> {
        match self {
            Self::Renamed => Ok(()),
            Self::Missing => Err("The record no longer exists.".into()),
            Self::EmptyTitle => Err(TitleError::Empty.to_string()),
            Self::TitleTooLong { maximum } => {
                let most = usize::try_from(maximum).unwrap_or(usize::MAX);
                Err(TitleError::TooLong { most }.to_string())
            }
        }
    }
}

impl Outcome for projects::RenameOutcome {
    type Success = ();

    fn into_result(self) -> Result<(), String> {
        match self {
            Self::Renamed => Ok(()),
            Self::ProjectMissing => Err("No such project.".into()),
            Self::EmptyName | Self::ControlCharacter => Err("Give the project a name.".into()),
        }
    }
}

impl Outcome for ChoiceOutcome {
    type Success = ();

    fn into_result(self) -> Result<(), String> {
        match self {
            Self::Saved => Ok(()),
            Self::Invalid(why) | Self::Missing(why) | Self::Conflict(why) => Err(why),
        }
    }
}

impl Outcome for ConnectGh {
    type Success = ();

    fn into_result(self) -> Result<(), String> {
        match self {
            Self::Connected => Ok(()),
            Self::Conflict(why) | Self::Invalid(why) | Self::Unavailable(why) => Err(why),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum StorageSave {
    Saved,
    Changed,
}

impl Outcome for StorageOutcome {
    type Success = StorageSave;

    fn into_result(self) -> Result<StorageSave, String> {
        match self {
            // A newer folder may already be visible when this reply arrives.
            Self::Saved(_) => Ok(StorageSave::Saved),
            Self::Changed(_) => Ok(StorageSave::Changed),
            Self::Refused(why) => Err(why),
        }
    }
}

/// Word a command's result. An internal call failure leaves the change unconfirmed.
pub fn worded<T: Outcome>(what: &str, answer: rrpc::Result<T>) -> Result<T::Success, String> {
    match answer {
        Ok(outcome) => outcome.into_result().map_err(|why| couldnt_because(what, &why)),
        Err(Error::Internal) => Err(format!("Tried to {what}, but the hub couldn't confirm the change.")),
        Err(error) => Err(couldnt_call(what, error)),
    }
}

const NEEDS_UPDATE: &str = "this hub can't do that until it's updated";

pub fn couldnt_call(what: &str, error: Error) -> String {
    if matches!(error, Error::Timeout | Error::Disconnected) {
        format!("Tried to {what}, but {NO_RESPONSE}.")
    } else if matches!(error, Error::Unsupported | Error::Incompatible) {
        couldnt_because(what, NEEDS_UPDATE)
    } else {
        couldnt_because(what, &error.to_string())
    }
}

/// Worded to follow "Couldn't …: ". A refusal's own message is meant for a person, so it's said as it is.
pub fn reason(e: &ClientError) -> String {
    if e.is_unsupported() {
        return NEEDS_UPDATE.to_string();
    }
    if e.no_response() {
        return NO_RESPONSE.to_string();
    }
    e.to_string()
}

/// `what` is what the person asked for, such as "rename the workspace".
/// A timeout or disconnect after admission leaves the change unconfirmed.
pub fn couldnt(what: &str, e: &ClientError) -> String {
    if let ClientError::Rpc(error) = e {
        return couldnt_call(what, *error);
    }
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
    fn legacy_errors_explain_refusals_and_call_failures() {
        let said = |e: ClientError| couldnt("disconnect it", &e);

        for too_old in [refused(ErrorCode::Unsupported), rrpc::Error::Unsupported.into()] {
            assert_eq!(said(too_old), "Couldn't disconnect it: this hub can't do that until it's updated");
        }
        assert_eq!(said(refused(ErrorCode::NotFound)), "Couldn't disconnect it: no such account");
        assert_eq!(said(rrpc::Error::TooLarge.into()), "Couldn't disconnect it: message exceeds the size limit");
        for error in [
            rrpc::Error::Timeout.into(),
            rrpc::Error::Disconnected.into(),
            std::io::Error::from(std::io::ErrorKind::ConnectionReset).into(),
        ] {
            assert_eq!(reason(&error), "the hub didn't respond");
            assert_eq!(said(error), "Tried to disconnect it, but the hub didn't respond.");
        }
    }

    #[test]
    fn what_the_hub_no_longer_has_is_named() {
        assert_eq!(gone("app"), "The hub no longer has this app.");
    }

    #[test]
    fn the_caller_can_act_on_a_request_for_confirmation_and_show_a_refusal() {
        #[derive(Debug, PartialEq)]
        enum Edit {
            Applied,
            NeedsConfirmation,
        }

        let answer = |result: Result<Edit, &str>| worded("edit the project", Ok(result));

        assert_eq!(answer(Ok(Edit::Applied)), Ok(Edit::Applied));
        assert_eq!(answer(Ok(Edit::NeedsConfirmation)), Ok(Edit::NeedsConfirmation));
        assert_eq!(answer(Err("Project missing.")), Err("Couldn't edit the project: Project missing.".into()));
    }

    #[test]
    fn a_rename_acknowledges_success_and_explains_a_refusal_or_error() {
        let said = |answer| worded("rename the chat", answer);
        assert_eq!(said(Ok(RenameOutcome::Renamed)), Ok(()));
        for (answer, why) in [
            (Ok(RenameOutcome::Missing), "Couldn't rename the chat: The record no longer exists."),
            (Ok(RenameOutcome::EmptyTitle), "Couldn't rename the chat: a title can't be empty"),
            (
                Ok(RenameOutcome::TitleTooLong { maximum: 80 }),
                "Couldn't rename the chat: a title can be at most 80 characters",
            ),
            (Err(rrpc::Error::Unsupported), "Couldn't rename the chat: this hub can't do that until it's updated"),
            (Err(rrpc::Error::Incompatible), "Couldn't rename the chat: this hub can't do that until it's updated"),
            (Err(rrpc::Error::Malformed), "Couldn't rename the chat: malformed message"),
            (Err(rrpc::Error::Timeout), "Tried to rename the chat, but the hub didn't respond."),
            (Err(rrpc::Error::Disconnected), "Tried to rename the chat, but the hub didn't respond."),
            (Err(rrpc::Error::Internal), "Tried to rename the chat, but the hub couldn't confirm the change."),
        ] {
            assert_eq!(said(answer), Err(why.to_string()));
        }
    }
}
