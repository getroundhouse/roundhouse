//! The hub is asked who `gh` is each time the panel opens, since `gh` can be logged in or out at any time.

use client_core::records::Snapshot;
use client_ui::QueryHandle;
use gpui_kit::{Context, Task, Window};
use protocol::client::github_accounts::GithubLoginsClient;
use protocol::model::{GhLogin, GhLoginWorks, GithubLoginKind, GithubUsername};

use super::kept::{Kept, Shows};
use super::words;

pub(super) struct ChoosingPanel {
    /// `None` while there's no hub to ask.
    pub(super) gh: Option<QueryHandle<GhLogin>>,
    pub(super) refused: Option<String>,
    /// It goes with the panel.
    connecting: Option<Task<()>>,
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

impl ChoosingPanel {
    pub(super) fn connecting(&self) -> bool {
        self.connecting.is_some()
    }
}

impl Kept {
    pub(super) fn open_choosing(&mut self, cx: &mut Context<Self>) {
        let gh = self.asking.as_ref().map(|a| QueryHandle::new(&a.hub, |api: GithubLoginsClient| api.gh_login(), cx));
        self.open(Shows::Choosing(ChoosingPanel { gh, refused: None, connecting: None }), cx);
    }

    pub(super) fn use_gh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asking) = self.asking.clone() else { return };
        let Some(panel) = self.choosing_panel_mut().filter(|panel| !panel.connecting()) else { return };
        let connecting = asking.hub.connect_gh();
        panel.refused = None;
        panel.connecting = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = connecting.recv().await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(()) => this.put_away_panel(window, cx),
                Err(e) => {
                    let Some(panel) = this.choosing_panel_mut() else { return };
                    (panel.refused, panel.connecting) = (Some(words::couldnt("use gh's login", &e)), None);
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    fn choosing_panel_mut(&mut self) -> Option<&mut ChoosingPanel> {
        let Some(Shows::Choosing(panel)) = self.panel.as_mut().map(|panel| &mut panel.shows) else { return None };
        Some(panel)
    }
}
