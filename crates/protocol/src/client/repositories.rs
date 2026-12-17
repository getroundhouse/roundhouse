use crate::model::{ProjectId, RepoOrigin, RepositoryId, Rev};

/// All active projects by name and ID, with their membership at the same revision.
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub struct Selections {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub projects: Vec<Selection>,
}

/// The first member is the default. The remaining members follow in registration order.
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub struct Selection {
    #[n(1)]
    pub id: ProjectId,
    #[n(2)]
    pub name: String,
    #[n(3)]
    pub first: Member,
    #[n(4)]
    pub rest: Vec<Member>,
}

#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub struct Member {
    #[n(1)]
    pub id: RepositoryId,
    #[n(2)]
    pub name: String,
    #[n(3)]
    pub origin: RepoOrigin,
}

#[rrpc::service]
pub trait Repositories {
    /// Snapshot only. The list can span several frames.
    #[subscription]
    fn selections() -> Snapshot<Selections>;
}
