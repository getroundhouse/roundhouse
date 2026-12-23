//! The panel keeps what's chosen until Save hands it to the hub, so the row draws the reserve only once the hub has it.

use client_ui::CommandHandle;
use gpui_kit::component::v_flex;
use gpui_kit::{App, Context, Div, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::Typeset as _;
use protocol::client::account_limits::Heard;
use protocol::client::accounts::AgentAccountsClient;
use protocol::model::{Account, AccountId, Reserve};

use super::kept::Kept;

/// All of the week keeps the account out of Automatic.
pub(in super::super) const CHOICES: [(Option<Reserve>, &str); 5] = [
    (None, "None"),
    (Reserve::new(10), "10%"),
    (Reserve::new(25), "25%"),
    (Reserve::new(50), "50%"),
    (Some(Reserve::ALL), "All"),
];

/// About as wide as the switch above it.
const WEEK_WIDTH: Pixels = px(320.0);

pub(super) struct Reserving {
    pub(super) account: AccountId,
    pub(super) chosen: Option<Reserve>,
    pub(super) save: CommandHandle,
}

impl Kept {
    pub(super) fn open_reserving(&mut self, account: &Account, cx: &mut Context<Self>) {
        let (account, chosen) = (account.id.clone(), account.reserve);
        self.reserving = Some(Reserving { account, chosen, save: CommandHandle::new(cx) });
        cx.notify();
    }

    pub(super) fn choose_reserve(&mut self, chosen: Option<Reserve>, cx: &mut Context<Self>) {
        if let Some(reserving) = self.reserving.as_mut() {
            reserving.chosen = chosen;
            cx.notify();
        }
    }

    pub(super) fn save_reserve(&mut self, window: &Window, cx: &mut Context<Self>) {
        let (Some(asking), Some(reserving)) = (&self.asking, &self.reserving) else { return };
        let (account, percent) = (reserving.account.clone(), reserving.chosen.map(Reserve::percent));
        reserving.save.start_then(
            "save it",
            &asking.hub,
            |api: AgentAccountsClient| api.set_reserve(account, percent),
            |this: &mut Self, _, _, cx| this.close_reserving(cx),
            window,
            cx,
        );
    }

    pub(super) fn close_reserving(&mut self, cx: &mut Context<Self>) {
        self.reserving = None;
        cx.notify();
    }
}

pub(in super::super) fn says(chosen: Option<Reserve>) -> &'static str {
    match chosen {
        None => "Automatic can use all of its week.",
        Some(Reserve::ALL) => "Automatic never puts a chat on it. Only chats you put on it use it.",
        Some(_) => "Automatic stops putting new chats on it at this much left. You can still put one on it yourself.",
    }
}

/// `None` while no agent under it has heard of its week.
pub(in super::super) fn week(
    limits: &Heard,
    account: &Account,
    chosen: Option<Reserve>,
    now_ms: i64,
    window: &Window,
    cx: &App,
) -> Option<Div> {
    let colors = look::colors(cx);
    let week = limits.of(&account.id).week(now_ms)?;
    let left = week.left_percent()?;
    let resets = week.resets_at_ms.and_then(|at_ms| look::day_and_time(at_ms, cx)).map(|when| format!("Resets {when}"));
    // All of it reserved says so under the switch, and splits nothing off the bar.
    let reserved = chosen.filter(|reserve| *reserve != Reserve::ALL);
    let said = [
        Some(format!("{left}% of its week left")),
        resets,
        reserved.map(|reserve| crate::limits::reserve_said(left, reserve)),
    ];
    let said: Vec<String> = said.into_iter().flatten().collect();
    Some(
        v_flex()
            .gap(look::Space::Small)
            .child(div().w(WEEK_WIDTH).child(crate::limits::bar(left, reserved, crate::limits::BAR_IN_A_CARD, cx)))
            .child(div().typeset(look::Type::Detail, window).text_color(colors.text_faint).child(said.join(" · "))),
    )
}
