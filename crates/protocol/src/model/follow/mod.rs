mod pull_requests;
mod record;
pub use pull_requests::{FollowUntil, PullRequestProgress};
pub use record::{EndedWait, Follow, FollowEnd, FollowEnded, FollowOf, PullRequestFollow, ToldBy, Watching};
#[cfg(test)]
mod tests;
