//! The project names a client can read without opening a settings or repository list.

use std::time::Duration;

use crate::model::{ProjectId, Rev};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rename {
    #[n(1)]
    pub project: ProjectId,
    #[n(2)]
    pub name: String,
}

#[must_use]
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameOutcome {
    #[n(1)]
    Renamed {
        #[n(1)]
        name: String,
    },
    #[n(2)]
    ProjectMissing,
    #[n(3)]
    EmptyName,
    #[n(4)]
    ControlCharacter,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectList {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub projects: Vec<Summary>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    #[n(1)]
    pub id: ProjectId,
    #[n(2)]
    pub name: String,
    #[n(3)]
    pub revision: Rev,
}

impl Summary {
    pub fn by_name(&self, other: &Self) -> std::cmp::Ordering {
        (&self.name, &self.id).cmp(&(&other.name, &other.id))
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub first: Edit,
    #[n(3)]
    pub rest: Vec<Edit>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    #[n(1)]
    Replace(#[n(1)] Summary),
    #[n(2)]
    Removed(#[n(1)] ProjectId),
}

// Allow two seconds after registration for the remaining pages of an interactive read.
const OPEN: Duration = Duration::from_secs(3);
pub const INITIAL_READ: Duration = Duration::from_secs(5);
// A rename needs only the local writer and a short reply.
pub const RPC_TIMEOUT: Duration = Duration::from_secs(3);

#[rrpc::service]
pub trait Projects {
    #[subscription]
    fn summaries() -> State<ProjectList, Change>;

    #[rpc(timeout = RPC_TIMEOUT, retry = deduplicated)]
    fn rename(request: Rename) -> Command<RenameOutcome>;
}

#[rrpc::protocol(subscription_open_timeout = OPEN, subscription_read_timeout = INITIAL_READ)]
pub trait ClientToHub: Projects {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_negotiated_project_methods_use_the_new_connection() {
        let spec = ClientToHub::spec();
        assert_eq!(spec.direction, "ClientToHub");
        assert_eq!(spec.method("Projects.rename").unwrap().timeout, Some(Duration::from_secs(3)));
        assert_eq!(spec.open_timeout, Duration::from_secs(3));
        assert_eq!(spec.read_timeout, Duration::from_secs(5));
        let methods = spec.methods.iter().map(|m| (m.name, m.kind)).collect::<Vec<_>>();
        assert_eq!(
            methods,
            [
                ("Projects.summaries", rrpc::Kind::State),
                ("Projects.rename", rrpc::Kind::Command(rrpc::Retry::Deduplicated)),
            ]
        );
        assert_eq!(rrpc::RETENTION, crate::rpc::RETRY_WINDOW);
    }
}
