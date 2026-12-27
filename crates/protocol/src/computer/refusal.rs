use serde::{Deserialize, Serialize};

/// Why nothing was done, except for [`Refusal::OutcomeUnknown`].
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    #[n(1)]
    #[error("Someone already answered this request.")]
    AlreadyAnswered,
    #[n(2)]
    #[error("This request expired.")]
    Expired,
    #[n(3)]
    #[error("That answer doesn't fit this request.")]
    WrongScope,
    #[n(4)]
    #[error("That computer doesn't allow requests from this hub.")]
    AccessOff,
    #[n(5)]
    #[error("Access to that computer changed. Ask again.")]
    TargetChanged,
    #[n(6)]
    #[error("There's no such folder on that computer.")]
    UnknownFolder,
    #[n(9)]
    #[error("That computer is handling too many requests. Try again shortly.")]
    Busy,
    #[n(10)]
    #[error("That computer can't do this.")]
    Unsupported,
    #[n(11)]
    #[error("The person declined. Don't ask again unless they tell you to.")]
    Declined,
    #[n(13)]
    #[error("That computer isn't connected to this hub. Call `list_computers` for those that are.")]
    NotConnected,
    #[n(14)]
    #[error("This chat's agent isn't running.")]
    ChatUnavailable,
    #[n(17)]
    #[error("The command may have run. Check before trying again.")]
    OutcomeUnknown,
    #[n(18)]
    #[serde(other)]
    #[error("That computer refused.")]
    Unknown,
}
