use protocol::client::github_repositories::GithubRepositorySeen;

use crate::records::Snapshot;

/// One whose login has gone, such as an app's installation that was uninstalled, doesn't count.
pub fn accounts_connected(records: &Snapshot) -> bool {
    records.github_accounts().iter().any(|account| account.held_login.is_some())
}

/// As `ada, #7`, in the hub's order, giving an account's number while its user isn't known. One the records no
/// longer hold is left out.
pub fn who_can_see(records: &Snapshot, seen: &GithubRepositorySeen) -> String {
    let named = seen.seen_by.iter().filter_map(|id| records.github_account(id));
    named.map(|account| records.github_username(account).to_string()).collect::<Vec<_>>().join(", ")
}
