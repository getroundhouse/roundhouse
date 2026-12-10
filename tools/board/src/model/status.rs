/// Where a board stands. Only the owner moves one to `Ready`, as `docs/standards/design.md` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Being worked on, and not to be built.
    Exploring,
    /// The agent thinks it's settled, and the owner hasn't said so.
    ReadyForReview,
    /// The owner settled it, and it can be built.
    Ready,
}
