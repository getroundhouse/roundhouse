use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::v_flex;
use gpui_kit::{App, Entity, IntoElement, ParentElement as _, RenderOnce, ScrollHandle, Styled as _, Window, px};
use protocol::model::{GithubAccount, GithubSettings, SentCredential};

use super::super::account_row::{COLUMN_WIDTH, Columns};
use super::super::panel::OpenPanel;
use super::kept::Kept;
use super::words::Standing;
use super::{Asking, Body, OfHub, Page, PageId, Within, added, words};

/// Room for `Signed in` or `Token`, and for when a token ends.
pub(super) const COLUMNS: Columns = Columns { how: px(140.0), detail: px(200.0) };

pub(in super::super) fn page(hub: &OfHub) -> Page {
    let (records, asking) = (hub.records.clone(), hub.asking.clone());
    let draw = Box::new(move |within: &Within| {
        GitPage { records: records.clone(), asking: asking.clone(), within: within.clone() }.into_any_element()
    });
    Page { id: PageId::Git, name: "Git".into(), icon: Lucide::GitBranch, body: Body::Own { about: words::ABOUT, draw } }
}

#[derive(IntoElement)]
struct GitPage {
    records: Snapshot,
    asking: Option<Asking>,
    within: Within,
}

pub(super) struct Drawing<'a> {
    pub(super) kept: &'a Entity<Kept>,
    pub(super) records: &'a Snapshot,
    /// The page's scroll, to bring a panel into sight as it opens.
    pub(super) scroll: &'a ScrollHandle,
    pub(super) open_panel: &'a OpenPanel,
    /// The one moment every row says a time as of.
    pub(super) now_ms: i64,
    /// `None` until they've arrived.
    pub(super) github: Option<&'a GithubSettings>,
}

impl Drawing<'_> {
    /// There's a hub, and its settings have arrived.
    pub(super) fn can_ask(&self, cx: &App) -> bool {
        self.github.is_some() && self.kept.read(cx).can_ask()
    }

    pub(super) fn is_default(&self, account: &GithubAccount) -> bool {
        self.github.is_some_and(|github| github.account.as_ref() == Some(&account.id))
    }

    pub(super) fn sent(&self) -> Option<&SentCredential> {
        self.github?.sent_for_default()
    }

    /// The default account's standing is as the hub says what workers are sent for it. Until the hub says, as just
    /// after the default changes, it's as the account's record says.
    pub(super) fn standing(&self, account: &GithubAccount, cx: &App) -> Standing {
        match self.sent().filter(|_| self.is_default(account)) {
            Some(sent) => Standing::sent(sent, account.held_login.as_ref(), cx),
            None => Standing::of(account.held_login.as_ref(), self.now_ms, cx),
        }
    }
}

impl RenderOnce for GitPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kept = window.use_keyed_state("settings-git", cx, |_, _| Kept::default());
        let now_ms = look::now_ms(cx);
        let github = self.records.hub_settings().and_then(|settings| settings.github.as_ref());
        let changes_at_ms = changes_at_ms(self.records.github_accounts(), now_ms);
        let focus = self.within.focus.clone();
        kept.update(cx, |kept, cx| kept.drawn(self.asking, focus, &self.records, changes_at_ms, cx));
        let (scroll, open_panel) = (&self.within.scroll, &self.within.open_panel);
        let drawing = Drawing { kept: &kept, records: &self.records, scroll, open_panel, now_ms, github };
        v_flex()
            .w_full()
            .max_w(COLUMN_WIDTH)
            .gap(look::Space::XXLarge)
            .pb(look::Space::Large)
            .child(added::list(&drawing, window, cx))
    }
}

/// When the soonest login ends, so a token's row says it has, and a sign-in's that it's being renewed.
pub(super) fn changes_at_ms<'a>(accounts: impl IntoIterator<Item = &'a GithubAccount>, now_ms: i64) -> Option<i64> {
    let ends = accounts.into_iter().filter_map(|account| account.held_login.and_then(|held| held.ends_at_ms));
    ends.filter(|ends_at_ms| *ends_at_ms > now_ms).min()
}
