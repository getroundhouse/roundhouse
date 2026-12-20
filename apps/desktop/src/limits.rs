use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement as _, ParentElement as _, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px, relative,
};
use look::Typeset as _;
use protocol::client::account_limits::Heard;
use protocol::model::limits::{A_WEEK, Covers, Limit};
use protocol::model::{Account, Reserve};

pub(crate) const BAR_IN_A_CARD: Pixels = px(6.0);

/// A limit there's a name and a share left to draw for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shown {
    pub(crate) name: SharedString,
    pub(crate) left_percent: u8,
    pub(crate) limit: Limit,
}

/// One whose window has ended since it was heard has started again, so how much of it was used is no longer so. One
/// this build has no name for couldn't be told from another, and one that says no share has nothing to draw.
pub(crate) fn shown(limits: &[Limit], now_ms: i64) -> Vec<Shown> {
    let windows = shown_by_window(limits, now_ms).into_iter();
    windows.map(|shown| Shown { name: format!("{} limit", shown.name).into(), ..shown }).collect()
}

/// Where there's room for little more than how much is left of each, as on an account's row in Agents.
pub(crate) fn shown_by_window(limits: &[Limit], now_ms: i64) -> Vec<Shown> {
    let current = limits.iter().filter(|limit| limit.current(now_ms));
    current
        .filter_map(|limit| {
            Some(Shown { name: name(limit)?.into(), left_percent: limit.left_percent()?, limit: limit.clone() })
        })
        .collect()
}

/// How long it counts over, as `5h` or `7d`, then what its provider calls the thing it limits. `None` for one that
/// says neither, and for one over less than the account that doesn't say what.
fn name(limit: &Limit) -> Option<String> {
    if limit.covers != Covers::Account && limit.label.is_none() {
        return None;
    }
    let said: Vec<String> = limit.window_minutes.map(window_said).into_iter().chain(limit.label.clone()).collect();
    (!said.is_empty()).then(|| said.join(" "))
}

fn window_said(minutes: u32) -> String {
    const HOUR: u32 = 60;
    const DAY: u32 = 24 * HOUR;
    match minutes {
        days if days % DAY == 0 => format!("{}d", days / DAY),
        hours if hours % HOUR == 0 => format!("{}h", hours / HOUR),
        minutes => format!("{minutes}m"),
    }
}

/// Drawn at once, unlike the kit's bar, which glides to a new value. Once what's left is down to the reserve, it's in
/// the warning's colour, since a chat on it is spending what the person kept for themselves.
pub(crate) fn bar(left_percent: u8, reserve: Option<Reserve>, tall: Pixels, cx: &App) -> Div {
    let colors = look::colors(cx);
    let left = f32::from(left_percent.min(100)) / 100.0;
    let track = || div().h_full().rounded_full().bg(look::Strength::Soft.of(colors.text));
    let filled = |share: f32, fill| div().h_full().rounded_full().bg(fill).w(relative(share.clamp(0.0, 1.0)));
    let Some(reserve) = reserve else {
        return track().w_full().h(tall).child(filled(left, colors.text));
    };
    let fill = if reserve.reached_at(left_percent) { colors.warning } else { colors.text };
    let kept = f32::from(reserve.percent()) / 100.0;
    let rest = (kept < 1.0).then(|| track().flex_1().child(filled((left - kept) / (1.0 - kept), fill)));
    h_flex()
        .w_full()
        .h(tall)
        .gap(px(2.0))
        .child(track().w(relative(kept)).flex_shrink_0().child(filled(left / kept, fill)))
        .children(rest)
}

/// `None` while no agent under it has heard of its week.
pub(crate) fn week_left(limits: &Heard, account: &Account, now_ms: i64) -> Option<SharedString> {
    let left = limits.of(&account.id).week(now_ms)?.left_percent()?;
    Some(format!("{left}% of 7d").into())
}

/// The account's reserve for `limit`. Only its week has a reserve.
pub(crate) fn reserve_for(account: &Account, limit: &Limit) -> Option<Reserve> {
    account.reserve.filter(|_| limit.is_the_accounts(A_WEEK))
}

pub(crate) fn in_reserve(account: &Account, shown: &Shown) -> bool {
    reserve_for(account, &shown.limit).is_some_and(|reserve| reserve.reached_at(shown.left_percent))
}

pub(crate) fn reserve_said(left_percent: u8, reserve: Reserve) -> String {
    let percent = reserve.percent();
    if reserve.reached_at(left_percent) {
        format!("Using the {percent}% reserved")
    } else {
        format!("{percent}% reserved")
    }
}

/// A model's week is named by its provider's label for the model, which could be long, so the name is cut off before
/// how much is left is. It's the card's limit `at` that place in its list, since two can have the same name.
pub(crate) fn in_a_card(at: usize, shown: &Shown, reserve: Option<Reserve>, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let Shown { name, left_percent: left, limit } = shown;
    let left = *left;
    let in_reserve = reserve.is_some_and(|reserve| reserve.reached_at(left));
    let resets =
        limit.resets_at_ms.and_then(|at_ms| look::day_and_time(at_ms, cx)).map(|when| format!("Resets {when}"));
    let under: Vec<String> = resets.into_iter().chain(reserve.map(|reserve| reserve_said(left, reserve))).collect();
    let how_much = div().flex_none().emphasis().child(format!("{left}% left"));
    let said = h_flex()
        .justify_between()
        .gap(look::Space::Medium)
        .child(div().min_w_0().truncate().text_color(colors.text_muted).child(name.clone()))
        .child(if in_reserve { how_much.text_color(colors.warning) } else { how_much });
    let under = (!under.is_empty())
        .then(|| div().typeset(look::Type::Detail, window).text_color(colors.text_faint).child(under.join(" · ")));
    v_flex()
        .id(("limit", at))
        .role(Role::Label)
        .aria_label(said_in_a_card(shown, reserve, cx))
        .gap(look::Space::XSmall)
        .child(said)
        .child(bar(left, reserve, BAR_IN_A_CARD, cx))
        .children(under)
        .test_support()
        .into_any_element()
}

/// As `5h limit, 71% left, resets 3:00 PM`, then `25% reserved`.
pub(crate) fn said_in_a_card(shown: &Shown, reserve: Option<Reserve>, cx: &App) -> String {
    let Shown { name, left_percent: left, limit } = shown;
    let left = *left;
    let resets =
        limit.resets_at_ms.and_then(|at_ms| look::day_and_time(at_ms, cx)).map(|when| format!("resets {when}"));
    let reserved = reserve.map(|reserve| reserve_said(left, reserve).to_lowercase());
    let parts: Vec<String> = [Some(format!("{name}, {left}% left")), resets, reserved].into_iter().flatten().collect();
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use protocol::model::limits::{Amount, AtZero, FIVE_HOURS, Standing};

    use super::*;

    fn limit(window_minutes: Option<u32>, label: Option<&str>, resets_at_ms: Option<i64>) -> Limit {
        Limit {
            id: "made-up".into(),
            label: label.map(str::to_string),
            group: None,
            amount: Amount::Share { used_percent: 40 },
            window_minutes,
            resets_at_ms,
            covers: if label.is_some() { Covers::Other } else { Covers::Account },
            at_zero: AtZero::Stops,
            heard_at_ms: None,
            standing: Standing::Other,
        }
    }

    #[test]
    fn a_limit_that_has_started_again_since_it_was_heard_or_has_no_name_here_isnt_shown() {
        let ended = limit(Some(FIVE_HOURS), None, Some(999));
        let going = limit(Some(A_WEEK), None, Some(1_001));
        let open_ended = limit(Some(A_WEEK), None, None);
        let unnamed = limit(None, None, None);
        let whose = Limit { covers: Covers::Other, ..limit(Some(A_WEEK), None, None) };
        let fables = limit(Some(A_WEEK), Some("Fable"), None);
        let no_share = Limit { amount: Amount::Unknown, ..limit(Some(A_WEEK), None, None) };
        let all = [ended, going.clone(), open_ended.clone(), unnamed, whose, fables.clone(), no_share];
        let names = |shown: Vec<Shown>| {
            shown.into_iter().map(|shown| (shown.name.to_string(), shown.left_percent, shown.limit)).collect::<Vec<_>>()
        };

        assert_eq!(
            names(shown(&all, 1_000)),
            [
                ("7d limit".to_string(), 60, going.clone()),
                ("7d limit".to_string(), 60, open_ended),
                ("7d Fable limit".to_string(), 60, fables)
            ]
        );
        assert_eq!(shown(&[going], 1_001), [], "it starts again the moment its window ends");
    }

    #[test]
    fn only_the_accounts_week_has_a_reserve() {
        let account = Account { reserve: Reserve::new(25), ..protocol::fixtures::account("work") };
        let reserved = |limit: &Limit| reserve_for(&account, limit);
        let week = limit(Some(A_WEEK), None, None);

        assert_eq!(reserved(&week), Reserve::new(25));
        assert_eq!(reserved(&limit(Some(FIVE_HOURS), None, None)), None);
        assert_eq!(reserved(&limit(Some(A_WEEK), Some("Fable"), None)), None, "a model's week");
        let down_to_it = Shown { name: "7d".into(), left_percent: 25, limit: week.clone() };
        assert!(in_reserve(&account, &down_to_it));
        assert!(!in_reserve(&account, &Shown { left_percent: 26, ..down_to_it }));
        assert_eq!(reserve_for(&protocol::fixtures::account("none"), &week), None, "an account that reserves none");
    }

    #[test]
    fn a_limit_is_named_by_how_long_it_counts_over_then_by_what_it_limits() {
        let name = |window_minutes, label| {
            let limits = [limit(window_minutes, label, None)];
            let named = |shown: Vec<Shown>| shown.first().map(|shown| shown.name.to_string());
            (named(shown(&limits, 0)), named(shown_by_window(&limits, 0)))
        };
        let both = |name: &str, window: &str| (Some(name.to_string()), Some(window.to_string()));

        assert_eq!(name(Some(FIVE_HOURS), None), both("5h limit", "5h"));
        assert_eq!(name(Some(A_WEEK), None), both("7d limit", "7d"));
        assert_eq!(name(Some(A_WEEK), Some("Fable 5.1")), both("7d Fable 5.1 limit", "7d Fable 5.1"));
        assert_eq!(name(Some(30 * 24 * 60), None), both("30d limit", "30d"), "a window no build has heard of before");
        assert_eq!(name(Some(90), None), both("90m limit", "90m"));
        assert_eq!(name(None, Some("Credits")), both("Credits limit", "Credits"));
        assert_eq!(name(None, None), (None, None));
    }
}
