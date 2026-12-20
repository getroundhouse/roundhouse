pub(crate) use client_ui::limit_bar::{BAR_IN_A_CARD, bar};
use gpui_kit::{App, SharedString};
use protocol::client::account_limits::Heard;
use protocol::model::limits::{A_WEEK, Amount, Covers, FIVE_HOURS, Limit, Limits, Standing};
use protocol::model::{Account, ModelName, Reserve};

/// A limit there's a name and a share left to draw for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shown {
    pub(crate) name: SharedString,
    pub(crate) left_percent: u8,
    pub(crate) limit: Limit,
}

/// A chat's limits as its card lists them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct InAChat {
    /// The one or two its bars show, in their order.
    pub(crate) watched: Vec<Shown>,
    /// The heading the watched are listed under, where their provider has one.
    pub(crate) under: Option<SharedString>,
    /// The account's others under each heading, the headings as the hub lists them and each one's primary first.
    pub(crate) others: Vec<(Option<SharedString>, Vec<Shown>)>,
    /// What it has left that isn't a share, such as credits: each one's name, then the amount as its agent words it.
    pub(crate) balances: Vec<(SharedString, SharedString)>,
}

/// `model` is the chat's, which says which of the account's limits it spends from.
pub(crate) fn in_a_chat(limits: &[Limit], model: Option<&ModelName>, now_ms: i64) -> InAChat {
    let watched = Limits(limits).watched(model, now_ms);
    // Two that aren't under one heading, as the first two of limits that say no standing may not be, are each named
    // by what they limit instead.
    let group = |limit: &&Limit| limit.group.clone();
    let under = watched
        .first()
        .and_then(group)
        .filter(|under| watched.iter().all(|limit| group(limit).as_ref() == Some(under)));
    let mut others: Vec<(Option<SharedString>, Vec<Shown>)> = Vec::new();
    for shown in shown_by_window(limits, now_ms) {
        if watched.iter().any(|watched| watched.id == shown.limit.id) {
            continue;
        }
        let heading = shown.limit.group.clone().map(SharedString::from);
        let shown = Shown { name: in_a_line(&shown.limit).into(), ..shown };
        match others.iter_mut().find(|(of, _)| *of == heading) {
            Some((_, group)) => group.push(shown),
            None => others.push((heading, vec![shown])),
        }
    }
    // Each heading's as the two in full are: the primary, the secondary, then any others as the hub lists them.
    for (_, group) in &mut others {
        group.sort_by_key(|shown| match shown.limit.standing {
            Standing::Primary => 0,
            Standing::Secondary => 1,
            Standing::Other => 2,
        });
    }
    let in_full = |limit: &&Limit| {
        let name = in_full(limit, under.as_deref()).into();
        Some(Shown { name, left_percent: limit.left_percent()?, limit: (*limit).clone() })
    };
    let watched: Vec<Shown> = watched.iter().filter_map(in_full).collect();
    // Only beside limits the bars show, since the card opens from the bars.
    let balances = if watched.is_empty() { Vec::new() } else { balances(limits, now_ms) };
    InAChat { watched, under: under.map(SharedString::from), others, balances }
}

/// One with no share to draw and no name to go by is left out.
fn balances(limits: &[Limit], now_ms: i64) -> Vec<(SharedString, SharedString)> {
    let balance = |limit: &Limit| match (&limit.label, &limit.amount) {
        (Some(label), Amount::Balance { left, used_percent: None }) => Some((label.into(), left.into())),
        _ => None,
    };
    limits.iter().filter(|limit| limit.current(now_ms)).filter_map(balance).collect()
}

/// One of the two the bars show, which has a line to itself: by how long it counts over, then what it limits where
/// that isn't all the account does or the heading it's `under`.
fn in_full(limit: &Limit, under: Option<&str>) -> String {
    match &limit.label {
        Some(label) if under != Some(label) => {
            let window = limit.window_minutes.map(window_said);
            format!("{} limit", window.into_iter().chain([label.clone()]).collect::<Vec<_>>().join(" "))
        }
        _ => over(limit.window_minutes),
    }
}

/// One of the others: what it limits alone under a heading that isn't it, and as one in full otherwise.
fn in_a_line(limit: &Limit) -> String {
    match (&limit.label, &limit.group) {
        (Some(label), Some(group)) if label != group => label.clone(),
        _ => in_full(limit, limit.group.as_deref()),
    }
}

/// A limit named only by how long it counts over, in the words Settings has for the account's two.
fn over(window_minutes: Option<u32>) -> String {
    match window_minutes {
        Some(A_WEEK) => "Weekly limit".to_string(),
        Some(FIVE_HOURS) => "5-hour limit".to_string(),
        Some(minutes) => format!("{} limit", window_said(minutes)),
        None => "Limit".to_string(),
    }
}

/// One whose window has ended since it was heard has started again, so how much of it was used is no longer so. One
/// this build has no name for couldn't be told from another, and one that says no share has nothing to draw.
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

/// What one in full says under its bar: when it resets, or that none of it is used where it says no time and all of it
/// is left, then what's reserved of it. `None` with nothing to say.
pub(crate) fn under_in_a_card(shown: &Shown, reserve: Option<Reserve>, cx: &App) -> Option<SharedString> {
    let resets = shown.limit.resets_at_ms.and_then(|at_ms| look::day_and_time(at_ms, cx));
    let resets = resets.map(|when| format!("Resets {when}"));
    let unused = (shown.left_percent == 100).then(|| "Not used yet".to_string());
    let reserved = reserve.map(|reserve| reserve_said(shown.left_percent, reserve));
    let said: Vec<String> = resets.or(unused).into_iter().chain(reserved).collect();
    (!said.is_empty()).then(|| said.join(" · ").into())
}

/// As `Weekly limit, 71% left, resets 3:00 PM`, then `25% reserved`, after the heading it's under, since two
/// headings can each have a limit of the same name.
pub(crate) fn said_in_a_card(shown: &Shown, heading: Option<&str>, reserve: Option<Reserve>, cx: &App) -> String {
    let Shown { name, left_percent: left, limit } = shown;
    let left = *left;
    let heading = heading.map(str::to_string);
    let resets =
        limit.resets_at_ms.and_then(|at_ms| look::day_and_time(at_ms, cx)).map(|when| format!("resets {when}"));
    let reserved = reserve.map(|reserve| reserve_said(left, reserve).to_lowercase());
    let parts = [heading, Some(format!("{name}, {left}% left")), resets, reserved];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use protocol::model::limits::AtZero;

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
            names(shown_by_window(&all, 1_000)),
            [
                ("7d".to_string(), 60, going.clone()),
                ("7d".to_string(), 60, open_ended),
                ("7d Fable".to_string(), 60, fables)
            ]
        );
        assert_eq!(shown_by_window(&[going], 1_001), [], "it starts again the moment its window ends");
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
            shown_by_window(&limits, 0).first().map(|shown| shown.name.to_string())
        };

        assert_eq!(name(Some(FIVE_HOURS), None).as_deref(), Some("5h"));
        assert_eq!(name(Some(A_WEEK), Some("Fable 5.1")).as_deref(), Some("7d Fable 5.1"));
        assert_eq!(name(Some(30 * 24 * 60), None).as_deref(), Some("30d"), "a window no build has heard of before");
        assert_eq!(name(Some(90), None).as_deref(), Some("90m"));
        assert_eq!(name(None, Some("Credits")).as_deref(), Some("Credits"));
        assert_eq!(name(None, None), None);
    }

    fn said(id: &str, window_minutes: u32, standing: Standing) -> Limit {
        Limit { id: id.into(), standing, ..limit(Some(window_minutes), None, None) }
    }

    fn grouped(id: &str, window_minutes: u32, group: &str, model: &'static str) -> Limit {
        let standing = if window_minutes == A_WEEK { Standing::Primary } else { Standing::Secondary };
        Limit {
            label: Some(group.to_string()),
            group: Some(group.to_string()),
            covers: Covers::Models { models: vec![ModelName::named(model)] },
            ..said(id, window_minutes, standing)
        }
    }

    fn names(shown: &[Shown]) -> Vec<&str> {
        shown.iter().map(|shown| shown.name.as_ref()).collect()
    }

    #[test]
    fn a_chats_card_has_its_two_by_how_long_they_count_over_and_the_others_under_their_headings() {
        let fables = Limit {
            id: "fable".into(),
            group: Some("Weekly by model".to_string()),
            ..limit(Some(A_WEEK), Some("Fable 5.1"), None)
        };
        let opus = Limit { id: "opus".into(), label: Some("Opus".to_string()), ..fables.clone() };
        let claude = [said("5h", FIVE_HOURS, Standing::Secondary), said("7d", A_WEEK, Standing::Primary), fables, opus];

        let card = in_a_chat(&claude, Some(&ModelName::named("fable")), 0);

        assert_eq!(names(&card.watched), ["Weekly limit", "5-hour limit"], "the primary first");
        assert_eq!(card.under, None);
        let [(heading, models)] = card.others.as_slice() else { panic!("{:?}", card.others) };
        assert_eq!((heading.as_deref(), names(models)), (Some("Weekly by model"), vec!["Fable 5.1", "Opus"]));
    }

    #[test]
    fn a_chat_on_one_group_of_models_has_that_groups_two_and_the_other_group_below() {
        let agy = [
            grouped("g5", FIVE_HOURS, "Gemini Models", "neon"),
            grouped("o5", FIVE_HOURS, "Others", "opus"),
            grouped("g7", A_WEEK, "Gemini Models", "neon"),
            grouped("o7", A_WEEK, "Others", "opus"),
        ];

        let card = in_a_chat(&agy, Some(&ModelName::named("opus")), 0);

        let ids: Vec<&str> = card.watched.iter().map(|shown| shown.limit.id.as_str()).collect();
        assert_eq!((ids, card.under.as_deref()), (vec!["o7", "o5"], Some("Others")));
        assert_eq!(names(&card.watched), ["Weekly limit", "5-hour limit"], "its group is the heading over them");
        let [(heading, geminis)] = card.others.as_slice() else { panic!("{:?}", card.others) };
        assert_eq!((heading.as_deref(), names(geminis)), (Some("Gemini Models"), vec!["Weekly limit", "5-hour limit"]));
    }

    #[test]
    fn limits_that_say_no_standing_keep_their_old_names_under_no_heading() {
        let from_before = [
            limit(Some(FIVE_HOURS), None, None),
            Limit { id: "7d".into(), ..limit(Some(A_WEEK), None, None) },
            Limit { id: "fable".into(), ..limit(Some(A_WEEK), Some("Fable 5.1"), None) },
            Limit { id: "month".into(), ..limit(Some(30 * 24 * 60), None, None) },
        ];

        let card = in_a_chat(&from_before, None, 0);

        assert_eq!(names(&card.watched), ["5-hour limit", "Weekly limit"], "the first two as the hub lists them");
        let [(None, others)] = card.others.as_slice() else { panic!("{:?}", card.others) };
        assert_eq!(names(others), ["7d Fable 5.1 limit", "30d limit"]);
        assert_eq!(in_a_chat(&[], None, 0), InAChat::default());
    }

    #[test]
    fn two_that_arent_under_one_heading_are_each_named_by_what_they_limit() {
        let unsaid = |limit: Limit| Limit { standing: Standing::Other, ..limit };
        let from_before = [
            unsaid(grouped("large/5h", FIVE_HOURS, "Large models", "large")),
            unsaid(grouped("small/5h", FIVE_HOURS, "Small models", "small")),
        ];

        let card = in_a_chat(&from_before, None, 0);

        assert_eq!(card.under, None, "neither's heading is the other's");
        assert_eq!(names(&card.watched), ["5h Large models limit", "5h Small models limit"]);
    }

    #[test]
    fn a_balance_is_listed_by_its_name_in_its_agents_words_only_beside_limits_the_bars_show() {
        let credits = Limit {
            id: "credits".into(),
            amount: Amount::Balance { left: "1,250".to_string(), used_percent: None },
            covers: Covers::Account,
            ..limit(None, Some("Credits"), None)
        };
        let unnamed = Limit { id: "more".into(), label: None, ..credits.clone() };
        let week = said("7d", A_WEEK, Standing::Primary);

        let card = in_a_chat(&[week, credits.clone(), unnamed], None, 0);

        assert_eq!(names(&card.watched), ["Weekly limit"]);
        assert_eq!(card.others, [], "it isn't one of the limits with a bar");
        assert_eq!(card.balances, [("Credits".into(), "1,250".into())], "one with no name is left out");
        assert_eq!(in_a_chat(&[credits], None, 0), InAChat::default(), "with no bars there's no card to list it on");
    }

    #[gpui_kit::test]
    fn one_in_full_says_when_it_resets_or_that_its_unused_and_whats_reserved(cx: &mut gpui_kit::TestAppContext) {
        let shown = |left_percent, resets_at_ms| Shown {
            name: "Weekly limit".into(),
            left_percent,
            limit: limit(Some(A_WEEK), None, resets_at_ms),
        };
        cx.update(|cx| {
            let under = |shown: &Shown, reserve| under_in_a_card(shown, reserve, cx).map(|said| said.to_string());
            assert_eq!(under(&shown(100, None), None).as_deref(), Some("Not used yet"));
            assert_eq!(under(&shown(64, None), None), None, "partly used, and it doesn't say when it resets");
            let reserved = under(&shown(64, None), Reserve::new(25));
            assert_eq!(reserved.as_deref(), Some("25% reserved"));
            let resets = under(&shown(20, Some(4_102_444_800_000)), Reserve::new(25)).unwrap();
            assert!(resets.starts_with("Resets ") && resets.ends_with(" · Using the 25% reserved"), "{resets}");
        });
    }
}
