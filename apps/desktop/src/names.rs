use client_core::records::Snapshot;
use gpui_kit::SharedString;
use protocol::client::chat_lists::WorkspaceRow;
use protocol::client::providers::Configurations;
use protocol::model::{Account, ProviderName};

pub(crate) const MACHINE: &str = if cfg!(target_os = "macos") { "Mac" } else { "computer" };

pub(crate) const THIS_MACHINE: &str = if cfg!(target_os = "macos") { "This Mac" } else { "This computer" };

/// This machine, as a sentence names it after its first word, such as "The model is on this Mac."
pub(crate) const HERE: &str = if cfg!(target_os = "macos") { "this Mac" } else { "this computer" };

pub(crate) fn provider<'a>(list: Option<&'a Configurations>, name: &'a ProviderName) -> &'a str {
    list.and_then(|l| l.get(name)).map_or_else(|| name.as_str(), |p| p.label())
}

pub(crate) fn runs_on(list: Option<&Configurations>, workspace: &WorkspaceRow, local: &str) -> SharedString {
    if workspace.provider.is_local() {
        return local.to_owned().into();
    }
    provider(list, &workspace.provider).to_owned().into()
}

/// The name the person gave it, for one whose login they gave the hub, since a token doesn't say whose it is, and
/// otherwise its email. `None` when neither is known.
pub(crate) fn account(records: &Snapshot, account: &Account) -> Option<String> {
    let email = records.account_identity(account).email;
    let (first, then) = match account.login_agent {
        Some(_) => (account.name.clone(), email),
        None => (email, account.name.clone()),
    };
    first.or(then)
}

/// What to call an account: what `account` gives, or otherwise how it's logged in, or its ID.
pub(crate) fn called(records: &Snapshot, account: &Account) -> String {
    let login = || records.account_identity(account).login;
    self::account(records, account).or_else(login).unwrap_or_else(|| account.id.to_string())
}
