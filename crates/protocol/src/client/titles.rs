#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RenameRefusal {
    #[n(1)]
    #[error("The record no longer exists.")]
    Missing,
    #[n(2)]
    #[error("a title can't be empty")]
    EmptyTitle,
    #[n(3)]
    #[error("a title can be at most {maximum} characters")]
    TitleTooLong {
        #[n(1)]
        maximum: u32,
    },
    #[n(4)]
    #[error("The hub couldn’t accept this title.")]
    Unknown,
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
