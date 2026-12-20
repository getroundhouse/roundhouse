use super::sessions::SessionRename;
use super::workspaces::WorkspaceRename;
use crate::client_to_hub::RPC_TIMEOUT;

#[rrpc::service]
pub trait Chats {
    #[rpc(timeout = RPC_TIMEOUT)]
    fn rename(request: SessionRename) -> Command<RenameOutcome>;
}

#[rrpc::service]
pub trait Workspaces {
    #[rpc(timeout = RPC_TIMEOUT)]
    fn rename(request: WorkspaceRename) -> Command<RenameOutcome>;
}

#[must_use]
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameOutcome {
    /// The hub accepted the edit. Readers get the title from the record feed.
    #[n(1)]
    Renamed,
    #[n(2)]
    Missing,
    #[n(3)]
    EmptyTitle,
    #[n(4)]
    TitleTooLong {
        #[n(1)]
        maximum: u32,
    },
}

#[cfg(test)]
mod tests {
    use crate::client::v7::ClientToHub;

    #[test]
    fn manual_titles_use_separate_commands_on_seven() {
        for name in ["Chats.rename", "Workspaces.rename"] {
            let method = ClientToHub::spec().method(name).unwrap();
            assert_eq!(method.kind, rrpc::Kind::Command);
            assert_eq!(method.timeout, Some(std::time::Duration::from_secs(3)));
            assert!(!method.ordered);
        }
    }
}
