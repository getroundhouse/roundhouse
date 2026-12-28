/// The answer applies to this one use. It never permits replaying an action.
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum Permission {
    #[n(1)]
    Allowed,
    #[n(2)]
    Disabled,
    #[n(3)]
    ChatUnavailable,
    #[n(4)]
    Unsupported,
}

#[rrpc::service]
pub trait Computer {
    #[rpc(timeout = crate::worker::v7::RPC_TIMEOUT)]
    fn allowed(chat: crate::model::SessionId, run: crate::model::RunId) -> Query<Permission>;
}
