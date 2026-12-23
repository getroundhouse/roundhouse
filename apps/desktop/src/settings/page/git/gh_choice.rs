//! The hub is asked who `gh` is each time the panel opens, since `gh` can be logged in or out at any time.

use client_core::records::Snapshot;
use client_ui::{CommandHandle, QueryHandle};
use gpui_kit::{Context, Window};
use protocol::client::github_accounts::GithubLoginsClient;
use protocol::model::{GhLogin, GhLoginWorks, GithubLoginKind, GithubUsername};

use super::kept::{Kept, Shows};

pub(super) struct ChoosingPanel {
    /// `None` while there's no hub to ask.
    pub(super) gh: Option<QueryHandle<GhLogin>>,
    pub(super) connect: CommandHandle,
}

/// The `gh` login to offer: only one GitHub takes, and that no account holds as `gh`'s already. `None` while any
/// account's username isn't known, since it can't tell.
pub(super) fn offered<'a>(gh: &'a GhLogin, records: &Snapshot) -> Option<&'a GithubUsername> {
    let GhLogin::LoggedIn { username, works } = gh else { return None };
    let mut held = false;
    for account in records.github_accounts() {
        let name = records.github_username(account).known()?;
        held |= account.held_login.is_some_and(|held| held.how == GithubLoginKind::Gh)
            && name.as_str().eq_ignore_ascii_case(username.as_str());
    }
    (*works != GhLoginWorks::Refused && !held).then_some(username)
}

impl Kept {
    pub(super) fn open_choosing(&mut self, cx: &mut Context<Self>) {
        let gh = self.asking.as_ref().map(|a| QueryHandle::new(&a.hub, |api: GithubLoginsClient| api.gh_login(), cx));
        self.open(Shows::Choosing(ChoosingPanel { gh, connect: CommandHandle::new(cx) }), cx);
    }

    pub(super) fn use_gh(&mut self, window: &Window, cx: &mut Context<Self>) {
        let (Some(asking), Some(Shows::Choosing(panel))) = (&self.asking, self.panel.as_ref().map(|p| &p.shows)) else {
            return;
        };
        panel.connect.start_then(
            "use gh's login",
            &asking.hub,
            |api: GithubLoginsClient| api.connect_gh(),
            |this: &mut Self, _, window, cx| this.put_away_panel(window, cx),
            window,
            cx,
        );
    }
}
