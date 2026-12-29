//! The card over a chat's usage bars: the two limits the bars show in full, then the account's others a line each,
//! then what it has left that isn't a share, such as credits.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{CardKind, CardWidth, Region, Space, Type, Typeset as _};
use protocol::model::Reserve;

use crate::limit_bar::{BAR_IN_A_CARD, bar};

pub struct UsageLimit {
    pub name: SharedString,
    pub left_percent: u8,
    /// What one in full says under its bar, such as when it resets. Its line is kept with nothing to say.
    pub under: Option<SharedString>,
    pub reserve: Option<Reserve>,
    /// All of it in words, for someone who can't see it.
    pub said: SharedString,
}

/// Limits under the heading their provider lists them under, where it has one.
pub struct UsageGroup {
    pub heading: Option<SharedString>,
    pub limits: Vec<UsageLimit>,
}

/// An amount left in its provider's unit, which has no bar.
pub struct UsageBalance {
    pub name: SharedString,
    /// As its agent words it, such as `1,250`.
    pub left: SharedString,
}

pub struct Usage {
    pub heading: SharedString,
    pub plan: Option<SharedString>,
    /// The one or two the bars show, in their order.
    pub watched: UsageGroup,
    pub others: Vec<UsageGroup>,
    pub balances: Vec<UsageBalance>,
}

/// `whose` is what's said of the account, under a rule at the card's end.
pub fn usage_card(usage: Usage, whose: Option<AnyElement>, window: &Window, cx: &App) -> look::Card {
    let muted = look::colors(cx).text_muted;
    let Usage { heading, plan, watched, others, balances } = usage;
    let heading = h_flex()
        .justify_between()
        .child(div().emphasis().child(heading))
        .children(plan.map(|plan| div().text_color(muted).child(plan)));
    let mut at = 0..;
    let in_full = v_flex()
        .gap(Space::Medium)
        .children(group_heading(watched.heading, window, cx))
        .children(watched.limits.into_iter().zip(&mut at).map(|(limit, at)| full(at, &limit, window, cx)));
    let card = look::card(CardKind::Over, CardWidth::Small).region(Region::UsageCard).child(heading).child(in_full);
    let card = others.into_iter().fold(card, |card, group| {
        let lines = v_flex()
            .gap(Space::Small)
            .children(group_heading(group.heading, window, cx))
            .children(group.limits.into_iter().zip(&mut at).map(|(limit, at)| line(at, &limit, cx)));
        card.rule().child(lines)
    });
    let card = if balances.is_empty() {
        card
    } else {
        let lines = balances.into_iter().enumerate().map(|(at, balance)| amount(at, &balance, cx));
        card.rule().child(v_flex().gap(Space::Small).children(lines))
    };
    match whose {
        Some(whose) => card.rule().child(whose),
        None => card,
    }
}

/// Its name is cut off before how much is left is.
fn amount(at: usize, balance: &UsageBalance, cx: &App) -> AnyElement {
    let muted = look::colors(cx).text_muted;
    let row = h_flex()
        .justify_between()
        .gap(Space::Medium)
        .child(div().min_w_0().truncate().text_color(muted).child(balance.name.clone()))
        .child(div().flex_none().child(balance.left.clone()));
    v_flex()
        .id(("balance", at))
        .role(Role::Label)
        .aria_label(format!("{}, {}", balance.name, balance.left))
        .child(row)
        .test_support()
        .into_any_element()
}

fn group_heading(heading: Option<SharedString>, window: &Window, cx: &App) -> Option<Div> {
    let faint = look::colors(cx).text_faint;
    heading.map(|heading| div().w_full().truncate().typeset(Type::Detail, window).text_color(faint).child(heading))
}

/// It's the card's limit `at` that place in its list, since two can have the same name.
fn said(at: usize, limit: &UsageLimit) -> Stateful<Div> {
    v_flex().id(("limit", at)).role(Role::Label).aria_label(limit.said.clone())
}

/// Three lines whatever it says, so each is as tall as the next. Its name is cut off before how much is left is.
fn full(at: usize, limit: &UsageLimit, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let in_reserve = limit.reserve.is_some_and(|reserve| reserve.reached_at(limit.left_percent));
    let how_much = div().flex_none().emphasis().child(format!("{}% left", limit.left_percent));
    let named = h_flex()
        .justify_between()
        .gap(Space::Medium)
        .child(div().min_w_0().truncate().text_color(colors.text_muted).child(limit.name.clone()))
        .child(if in_reserve { how_much.text_color(colors.warning) } else { how_much });
    // A space that doesn't collapse, so the line is there.
    let under = limit.under.clone().unwrap_or_else(|| "\u{a0}".into());
    said(at, limit)
        .gap(Space::XSmall)
        .child(named)
        .child(bar(limit.left_percent, limit.reserve, BAR_IN_A_CARD, cx))
        .child(div().truncate().typeset(Type::Detail, window).text_color(colors.text_faint).child(under))
        .test_support()
        .into_any_element()
}

/// Without when it resets, which Settings says.
fn line(at: usize, limit: &UsageLimit, cx: &App) -> AnyElement {
    let muted = look::colors(cx).text_muted;
    let row = h_flex()
        .gap(Space::Medium)
        .child(div().flex_1().min_w_0().truncate().text_color(muted).child(limit.name.clone()))
        .child(div().flex_none().w(px(64.0)).child(bar(limit.left_percent, limit.reserve, px(4.0), cx)))
        .child(div().flex_none().w(px(64.0)).text_right().child(format!("{}% left", limit.left_percent)));
    said(at, limit).child(row).test_support().into_any_element()
}

pub const RESERVE_NOTE: &str = "This chat stays on this account. Automatic skips it for new chats.";

pub fn reserved_account(
    who: String,
    how: Option<String>,
    moving: Option<AnyElement>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let name = div().flex_1().min_w_0().truncate().text_color(colors.text_muted).child(who);
    let row = h_flex().gap(Space::Medium).child(name).children(moving);
    let detail = how.map(|how| div().truncate().typeset(Type::Detail, window).text_color(colors.text_faint).child(how));
    let note =
        div().whitespace_normal().typeset(Type::Detail, window).text_color(colors.text_muted).child(RESERVE_NOTE);
    v_flex()
        .id("account")
        .gap(Space::XSmall)
        .child(row)
        .children(detail)
        .child(note.mt(Space::XSmall))
        .test_support()
        .into_any_element()
}
