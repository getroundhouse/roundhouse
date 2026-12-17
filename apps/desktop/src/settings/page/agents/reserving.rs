//! The panel keeps what's chosen until Save hands it to the hub, so the row draws the reserve only once the hub has it.

use client_core::records::Snapshot;
use client_core::refusals;
use gpui_kit::component::v_flex;
use gpui_kit::{App, Context, Div, ParentElement as _, Pixels, Styled as _, Task, Window, div, px};
use look::Typeset as _;
use protocol::client::accounts::AccountSetReserve;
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
    /// It goes with the panel.
    pub(super) saving: Option<Task<()>>,
    pub(super) refused: Option<String>,
}

impl Kept {
    pub(super) fn open_reserving(&mut self, account: &Account, cx: &mut Context<Self>) {
        let (account, chosen) = (account.id.clone(), account.reserve);
        self.reserving = Some(Reserving { account, chosen, saving: None, refused: None });
        cx.notify();
    }

    pub(super) fn choose_reserve(&mut self, chosen: Option<Reserve>, cx: &mut Context<Self>) {
        if let Some(reserving) = self.reserving.as_mut() {
            reserving.chosen = chosen;
            cx.notify();
        }
    }

    pub(super) fn save_reserve(&mut self, cx: &mut Context<Self>) {
        let (Some(asking), Some(reserving)) = (self.asking.as_ref(), self.reserving.as_mut()) else { return };
        if reserving.saving.is_some() {
            return;
        }
        let (account, chosen) = (reserving.account.clone(), reserving.chosen);
        let saving = asking.hub.ask(AccountSetReserve { account, reserve: chosen });
        reserving.refused = None;
        reserving.saving = Some(cx.spawn(async move |this, cx| {
            let answer = saving.recv().await;
            let _ = this.update(cx, |this, cx| {
                // client-core takes in the account's record the reply carries, so the row draws it as the panel goes.
                match answer {
                    Ok(_) => this.reserving = None,
                    Err(e) => {
                        if let Some(reserving) = this.reserving.as_mut() {
                            (reserving.saving, reserving.refused) = (None, Some(refusals::couldnt("save it", &e)));
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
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
    records: &Snapshot,
    account: &Account,
    chosen: Option<Reserve>,
    now_ms: i64,
    window: &Window,
    cx: &App,
) -> Option<Div> {
    let colors = look::colors(cx);
    let week = records.account_limits(account).week(now_ms)?;
    let left = week.left_percent();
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
