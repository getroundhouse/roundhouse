//! Which of the hub's GitHub accounts can see a repository, by the names GitHub gives them, and whether the hub has any
//! connected to list repositories as.

use protocol::client::github_repositories::GithubRepositorySeen;

use crate::records::Snapshot;

/// Whether the hub holds a login for any GitHub account, which listing the repositories needs. One whose login has
/// gone, such as an app's installation that was uninstalled, doesn't count.
pub fn accounts_connected(records: &Snapshot) -> bool {
    records.github_accounts().iter().any(|account| account.held_login.is_some())
}

/// The accounts that can see `seen`, in the hub's order, the default's first, each by what GitHub calls its user, or
/// its number while that isn't known, as `ada, #7`. An account the records no longer hold is left out.
pub fn who_can_see(records: &Snapshot, seen: &GithubRepositorySeen) -> String {
    let named = seen.seen_by.iter().filter_map(|id| records.github_account(id));
    named.map(|account| records.github_username(account).to_string()).collect::<Vec<_>>().join(", ")
}
