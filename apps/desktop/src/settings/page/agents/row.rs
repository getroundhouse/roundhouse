use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::Typeset as _;
use protocol::model::{Account, Reserve};

use super::super::account_row::{self, Columns, Detail, Picture, Row, Tone};
use super::words::{self, Says, Standing};
use super::{Drawing, account_menu, card};

/// Room for `Max · Claude account`, and for `Ends in 30 days, on Dec 1, 2026` after its warning sign.
pub(super) const COLUMNS: Columns = Columns { how: px(160.0), detail: px(240.0) };
/// Beside its window and how much of it is left.
const BAR_WIDTH: Pixels = px(32.0);
/// As small as the bars beside Send.
const BAR: Pixels = px(4.0);

pub(super) fn row(drawing: &Drawing<'_>, account: &Account, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let standing = account.login_agent.map(|_| words::standing(account.held_login.as_ref(), drawing.now_ms, cx));
    let called = crate::names::called(drawing.records, account);
    let id = SharedString::from(format!("account-{}", account.id));
    let detail = match words::says(drawing.records, account, standing.as_ref(), drawing.now_ms) {
        Says::Standing(said, tone) => Some(Detail::Said(said, tone)),
        Says::Limits(limits) => Some(Detail::Drawn(limits_left(&id, &limits, drawing.layout.columns.is_none(), cx))),
        Says::NoLimitsYet => Some(Detail::Said(words::NO_LIMITS_YET.to_string(), Tone::Faint)),
        Says::Nothing => None,
    };
    let kept = drawing.kept.read(cx);
    let not_disconnected = kept.not_disconnected(&account.id).map(|said| {
        let line = div().pb(look::Space::Medium).typeset(look::Type::Body, window).text_color(colors.error);
        line.child(said.to_string()).into_any_element()
    });
    let selected = kept.panel.as_ref().is_some_and(|panel| panel.is_for(&account.id))
        || kept.reserving.as_ref().is_some_and(|reserve| reserve.account == account.id);
    let shown = Row {
        id,
        picture: Picture::Mark(Lucide::Bot),
        dim: standing == Some(Standing::Disconnected),
        default: drawing.is_default(account),
        how: words::how(drawing.records, account, drawing.agents).map(SharedString::from),
        detail,
        menu: account.login_agent.map(|agent| account_menu::menu(drawing, account, agent, &called, cx)),
        card: card::card(drawing.records, account, standing.as_ref(), drawing.now_ms, cx),
        name: called,
        under: not_disconnected.into_iter().collect(),
    };
    account_row::record(shown, drawing.layout.columns, selected, window, cx)
}

/// Said in words too, as one label, for assistive apps, which can't see the bars.
fn limits_left(
    id: &SharedString,
    limits: &[(SharedString, u8, Option<Reserve>)],
    compact: bool,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let muted = colors.text_muted;
    let each = limits.iter().map(|(window, left, reserve)| {
        let bar = crate::limits::bar(*left, *reserve, BAR, cx);
        let in_reserve = reserve.is_some_and(|reserve| reserve.reached_at(*left));
        let left = div().child(format!("{left}%"));
        h_flex()
            .flex_none()
            .gap(look::Space::Small)
            .child(window.clone())
            .child(div().flex_none().w(BAR_WIDTH).child(bar))
            .child(if in_reserve { left.text_color(colors.warning) } else { left })
    });
    let lines = if compact { gpui_kit::component::v_flex() } else { h_flex() };
    lines
        .id(SharedString::from(format!("{id}-says")))
        .role(Role::Label)
        .aria_label(words::limits_left(limits))
        .overflow_hidden()
        .gap(if compact { look::Space::XSmall } else { look::Space::Large })
        .text_color(muted)
        .children(each)
        .test_support()
        .into_any_element()
}

/// When what the rows say next changes: as a login starts to warn of its end or ends, as a limit shown starts again,
/// and at `next_day_at_ms` for what says a day.
pub(super) fn changes_at_ms<'a>(
    records: &Snapshot,
    accounts: impl Iterator<Item = &'a Account>,
    now_ms: i64,
    next_day_at_ms: Option<i64>,
) -> Option<i64> {
    let mut at_ms = Vec::new();
    let mut says_a_day = false;
    for account in accounts {
        let held = account.held_login.filter(|held| held.ends_at_ms.is_some_and(|ends_at_ms| ends_at_ms > now_ms));
        let heard = records.account_limits(account).0.iter();
        let resets = heard.filter_map(|limit| limit.resets_at_ms).filter(|at_ms| *at_ms > now_ms);
        says_a_day |= account.used_at_ms.is_some() || held.is_some() || resets.clone().next().is_some();
        let ends = held.iter().flat_map(|held| [words::warns_from_ms(held), held.ends_at_ms]).flatten();
        at_ms.extend(ends.chain(resets).filter(|at_ms| *at_ms > now_ms));
    }
    at_ms.extend(next_day_at_ms.filter(|_| says_a_day));
    at_ms.into_iter().min()
}
