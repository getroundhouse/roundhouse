use client_core::records::Snapshot;
use gpui_kit::base::ObservedElement;
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::Region;
use protocol::model::{Account, Reserve, UsageLimit};

use super::super::account_row::Card;
use super::words::{self, Standing};

/// `None` when it would say nothing.
pub(super) fn card(
    records: &Snapshot,
    account: &Account,
    standing: Option<&Standing>,
    now_ms: i64,
    cx: &App,
) -> Option<Card> {
    let ends = standing.and_then(words::ends).map(str::to_string);
    let lines: Vec<String> = [words::last_used(account, now_ms, cx), ends].into_iter().flatten().collect();
    let heard = records.account_limits(account).0;
    let limits: Vec<Limit> = crate::limits::shown(heard, now_ms)
        .into_iter()
        .map(|(name, limit)| {
            let reserve = crate::limits::reserve_for(account, &limit);
            (name, limit, reserve)
        })
        .collect();
    let none_heard = heard.is_empty() && !words::on_plan(records, account);
    if lines.is_empty() && limits.is_empty() && !none_heard {
        return None;
    }
    let limits_said =
        limits.iter().map(|(name, limit, reserve)| crate::limits::said_in_a_card(name, limit, *reserve, cx));
    let none_said = none_heard.then(|| words::NO_LIMITS_YET.to_string());
    let said: Vec<String> =
        lines.iter().cloned().chain(limits_said).chain(none_said).map(|line| format!("{line}.")).collect();
    Some(Card {
        said: said.join(" "),
        shown: Box::new(move |window, cx| shown(&lines, &limits, none_heard, window, cx)),
    })
}

type Limit = (SharedString, UsageLimit, Option<Reserve>);

/// Draws the account's card as wide as the chat's card of the account's limits, which says them the same way.
fn shown(lines: &[String], limits: &[Limit], none_heard: bool, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let lines = (!lines.is_empty()).then(|| {
        let each = lines.iter().enumerate().map(|(at, line)| said(("line", at), line.clone()));
        v_flex().gap(look::Space::XSmall).text_color(colors.text_muted).children(each)
    });
    let each = limits
        .iter()
        .enumerate()
        .map(|(at, (name, limit, reserve))| crate::limits::in_a_card(at, name, limit, *reserve, window, cx));
    let none = none_heard.then(|| said("no-limits", words::NO_LIMITS_YET.to_string()).text_color(colors.text_faint));
    let any_below = !limits.is_empty() || none_heard;
    let below = any_below.then(|| v_flex().gap(look::Space::Medium).children(each).children(none));
    let card = look::card(look::CardKind::Over, look::CardWidth::Small).region(Region::AccountCard);
    let card = match lines {
        Some(lines) if any_below => card.child(lines).rule(),
        lines => card.children(lines),
    };
    card.children(below).into_any_element()
}

fn said(id: impl Into<ElementId>, line: String) -> ObservedElement<Stateful<Div>> {
    div().id(id).role(Role::Label).aria_label(line.clone()).child(line).test_support()
}
