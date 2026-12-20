use super::*;
use crate::model::{ModelName, Reserve};

const NOW: i64 = 1_000;
const LATER: i64 = 9_000;

fn limit(id: &str, used_percent: u8, window_minutes: u32) -> Limit {
    Limit {
        id: id.into(),
        label: None,
        group: None,
        amount: Amount::Share { used_percent },
        window_minutes: Some(window_minutes),
        resets_at_ms: Some(LATER),
        covers: Covers::Account,
        at_zero: AtZero::Stops,
        heard_at_ms: None,
        standing: Standing::Other,
    }
}

fn models(names: &[&'static str]) -> Covers {
    Covers::Models { models: names.iter().map(|name| ModelName::named(name)).collect() }
}

fn ids(limits: impl Iterator<Item = impl std::borrow::Borrow<Limit>>) -> Vec<String> {
    limits.map(|limit| limit.borrow().id.to_string()).collect()
}

/// Two windows on the whole account, one model's own week, a week of one surface, and a balance the account goes
/// on into once its week is spent.
fn windows_a_models_week_and_credits() -> Vec<Limit> {
    vec![
        limit("five_hour", 12, FIVE_HOURS),
        Limit { at_zero: AtZero::Continues, ..limit("seven_day", 100, A_WEEK) },
        Limit {
            label: Some("Fable".into()),
            covers: models(&["fable", "claude-fable-5-2"]),
            ..limit("weekly_scoped/model/Fable", 100, A_WEEK)
        },
        Limit {
            label: Some("In the browser".into()),
            covers: Covers::Other,
            ..limit("weekly_scoped/surface/browser", 100, A_WEEK)
        },
        Limit {
            label: Some("Usage credits".into()),
            amount: Amount::Balance { left: "$12.40".into(), used_percent: None },
            window_minutes: None,
            resets_at_ms: None,
            at_zero: AtZero::Continues,
            ..limit("credits", 0, 0)
        },
    ]
}

/// Two windows of the account's limit on every model, and another model's own limit, which names no model a
/// person would know it by and says nothing of how long it counts over.
fn windows_by_minutes_and_a_limit_of_no_known_length() -> Vec<Limit> {
    vec![
        limit("codex/primary", 30, FIVE_HOURS),
        limit("codex/secondary", 55, A_WEEK),
        Limit { window_minutes: None, covers: Covers::Other, ..limit("codex_other/primary", 100, 0) },
    ]
}

/// Two groups of models, each with its own five hours and its own week. Nothing has been used of the second, so
/// it says no time it starts again.
fn two_groups_each_with_two_windows() -> Vec<Limit> {
    let gemini = || models(&["gemini-4-neon", "gemini-4-carbon"]);
    let others = || models(&["claude-opus-5-5", "gpt-6"]);
    let grouped = |id, group: &str, used, window, covers| Limit {
        group: Some(group.into()),
        covers,
        ..said(limit(id, used, window))
    };
    vec![
        grouped("gemini-5h", "Gemini models", 6, FIVE_HOURS, gemini()),
        grouped("gemini-weekly", "Gemini models", 28, A_WEEK, gemini()),
        Limit { resets_at_ms: None, ..grouped("3p-5h", "Claude and GPT models", 0, FIVE_HOURS, others()) },
        grouped("3p-weekly", "Claude and GPT models", 100, A_WEEK, others()),
    ]
}

#[test]
fn each_agents_limits_keep_all_they_say_on_the_wire_and_as_the_hub_keeps_them() {
    for limits in [
        windows_a_models_week_and_credits(),
        windows_by_minutes_and_a_limit_of_no_known_length(),
        two_groups_each_with_two_windows(),
    ] {
        let sent: Vec<Limit> = rrpc::decode(&rrpc::encode(&limits).unwrap()).unwrap();
        let kept: Vec<Limit> = serde_json::from_str(&serde_json::to_string(&limits).unwrap()).unwrap();

        assert_eq!((sent, kept), (limits.clone(), limits));
    }
}

#[test]
fn a_newer_word_for_how_much_what_it_covers_or_what_it_does_at_zero_decides_nothing() {
    #[rrpc::message]
    enum NewerCovers {
        #[n(9)]
        Organization,
    }
    #[rrpc::message]
    enum NewerAtZero {
        #[n(9)]
        Slows,
    }
    #[rrpc::message]
    enum NewerAmount {
        #[n(9)]
        Counted {
            #[n(1)]
            left: u64,
        },
    }

    let covers: Covers = rrpc::decode(&rrpc::encode(NewerCovers::Organization).unwrap()).unwrap();
    let at_zero: AtZero = rrpc::decode(&rrpc::encode(NewerAtZero::Slows).unwrap()).unwrap();
    let amount: Amount = rrpc::decode(&rrpc::encode(NewerAmount::Counted { left: 0 }).unwrap()).unwrap();
    let counted = Limit { amount, ..limit("requests", 0, A_WEEK) };
    let pool = Limit { covers, ..limit("pool", 40, A_WEEK) };
    let slowed = Limit { at_zero, ..limit("slowed", 100, FIVE_HOURS) };

    assert_eq!((&pool.covers, slowed.at_zero), (&Covers::Other, AtZero::Unknown));
    assert_eq!((&counted.amount, counted.left_percent()), (&Amount::Unknown, None));
    let limits = [counted, pool, slowed];
    assert!(ids(Limits(&limits).used_up(NOW)).is_empty());
    assert_eq!(Limits(&limits).week(NOW), None);
}

#[test]
fn the_week_is_the_accounts_own_share_of_seven_days_until_it_starts_again() {
    let claude = windows_a_models_week_and_credits();
    let agy = two_groups_each_with_two_windows();
    let by_minutes = windows_by_minutes_and_a_limit_of_no_known_length();

    assert_eq!(ids(Limits(&claude).week(NOW).into_iter()), ["seven_day"]);
    assert_eq!(ids(Limits(&by_minutes).week(NOW).into_iter()), ["codex/secondary"]);
    assert_eq!(Limits(&agy).week(NOW), None, "neither group's week is the whole account's");
    assert_eq!(Limits(&claude).week(LATER), None);
    assert_eq!(Limits(&[]).week(NOW), None);
}

/// As the adapters say: the week is primary and five hours secondary.
fn said(limit: Limit) -> Limit {
    let standing = match limit.window_minutes {
        Some(A_WEEK) => Standing::Primary,
        Some(FIVE_HOURS) => Standing::Secondary,
        _ => Standing::Other,
    };
    Limit { standing, ..limit }
}

fn watched(limits: &[Limit], model: Option<&'static str>) -> Vec<String> {
    let model = model.map(ModelName::named);
    ids(Limits(limits).watched(model.as_ref(), NOW).into_iter())
}

#[test]
fn a_chats_two_are_the_primary_then_the_secondary_of_what_its_model_spends_from() {
    let fables = Limit { covers: models(&["fable"]), ..limit("seven_days/fable", 90, A_WEEK) };
    let claude = [said(limit("five_hours", 12, FIVE_HOURS)), said(limit("seven_days", 40, A_WEEK)), fables];
    let agy = two_groups_each_with_two_windows();

    assert_eq!(watched(&claude, Some("fable")), ["seven_days", "five_hours"], "its own week is neither");
    assert_eq!(watched(&claude, Some("opus")), ["seven_days", "five_hours"]);
    assert_eq!(watched(&agy, Some("gemini-4-carbon")), ["gemini-weekly", "gemini-5h"]);
    assert_eq!(watched(&agy, Some("gpt-6")), ["3p-weekly", "3p-5h"]);
}

#[test]
fn with_no_chat_or_a_model_no_limit_names_they_are_the_primary_with_least_left_and_its_secondary() {
    let agy = two_groups_each_with_two_windows();

    assert_eq!(watched(&agy, None), ["3p-weekly", "3p-5h"], "its week is spent, and the other's isn't");
    assert_eq!(watched(&agy, Some("gemini-9-neon")), ["3p-weekly", "3p-5h"]);
    let gemini_only: Vec<Limit> = agy.into_iter().filter(|limit| limit.id.as_str() != "3p-weekly").collect();
    assert_eq!(watched(&gemini_only, None), ["gemini-weekly", "gemini-5h"], "not the other group's five hours");
}

#[test]
fn groups_that_dont_say_their_models_still_pair_a_week_with_the_five_hours_of_its_group() {
    let unsaid = |limit: Limit| Limit { covers: Covers::Other, ..limit };
    let agy: Vec<Limit> = two_groups_each_with_two_windows().into_iter().map(unsaid).collect();

    assert_eq!(watched(&agy, Some("gemini-4-neon")), ["3p-weekly", "3p-5h"], "not the first group's five hours");
}

#[test]
fn one_heard_alone_is_shown_alone_and_limits_that_dont_say_are_shown_by_the_first_two() {
    let five_hours = said(limit("five_hours", 12, FIVE_HOURS));
    let ended = Limit { resets_at_ms: Some(NOW), ..said(limit("seven_days", 40, A_WEEK)) };
    let from_before = [limit("five_hours", 12, FIVE_HOURS), limit("seven_days", 40, A_WEEK), limit("more", 1, 60)];
    let no_share = Limit { amount: Amount::Unknown, ..said(limit("seven_days", 40, A_WEEK)) };

    assert_eq!(watched(std::slice::from_ref(&five_hours), None), ["five_hours"]);
    assert_eq!(watched(&[five_hours.clone(), ended], None), ["five_hours"], "a week that has started again");
    assert_eq!(watched(&[five_hours, no_share], None), ["five_hours"], "nothing to show of it");
    assert_eq!(watched(&from_before, Some("fable")), ["five_hours", "seven_days"]);
    assert!(watched(&[], None).is_empty());
}

#[test]
fn a_limit_from_before_any_said_its_standing_reads_as_other_sent_or_kept() {
    #[rrpc::message]
    struct Before {
        #[n(1)]
        id: LimitId,
        #[n(2)]
        label: Option<String>,
        #[n(3)]
        group: Option<String>,
        #[n(4)]
        amount: Amount,
        #[n(5)]
        window_minutes: Option<u32>,
        #[n(6)]
        resets_at_ms: Option<i64>,
        #[n(7)]
        covers: Covers,
        #[n(8)]
        at_zero: AtZero,
        #[n(9)]
        heard_at_ms: Option<i64>,
    }
    #[rrpc::message]
    enum Newer {
        #[n(9)]
        Tertiary,
    }
    let week = limit("seven_days", 40, A_WEEK);
    let Limit { id, label, group, amount, window_minutes, resets_at_ms, covers, at_zero, heard_at_ms, .. } =
        week.clone();
    let before = Before { id, label, group, amount, window_minutes, resets_at_ms, covers, at_zero, heard_at_ms };
    let mut kept = serde_json::to_value(said(week.clone())).unwrap();
    assert_eq!(kept.as_object_mut().unwrap().remove("standing"), Some("primary".into()));

    let sent: Limit = rrpc::decode(&rrpc::encode(&before).unwrap()).unwrap();
    let kept: Limit = serde_json::from_value(kept).unwrap();
    let newer: Standing = rrpc::decode(&rrpc::encode(Newer::Tertiary).unwrap()).unwrap();

    assert_eq!((sent, kept), (week.clone(), week));
    assert_eq!(newer, Standing::Other);
    assert_eq!(serde_json::from_str::<Standing>("\"tertiary\"").unwrap(), Standing::Other);
}

#[test]
fn a_reserve_is_reached_once_the_week_is_down_to_it() {
    let week = |used_percent, resets_at_ms| Limit { resets_at_ms, ..limit("seven_day", used_percent, A_WEEK) };
    let in_reserve = |reserve, limits: Vec<Limit>| Limits(&limits).in_reserve(Reserve::new(reserve), NOW);

    assert!(!in_reserve(25, vec![week(74, Some(LATER))]), "26% left of a quarter reserved");
    assert!(in_reserve(25, vec![week(75, Some(LATER))]), "down to it");
    assert!(!in_reserve(25, vec![week(90, Some(NOW))]), "a week that has started again since");
    assert!(!in_reserve(25, Vec::new()), "a week nobody has heard");
    assert!(!in_reserve(25, vec![limit("five_hour", 100, FIVE_HOURS)]), "only the week has a reserve");
    assert!(!Limits(&[week(100, None)]).in_reserve(None, NOW), "none reserved");
}

#[test]
fn any_spent_limit_that_stops_its_chats_is_used_up_until_it_starts_again() {
    let claude = windows_a_models_week_and_credits();
    let agy = two_groups_each_with_two_windows();
    let balance = |used_percent| Limit {
        amount: Amount::Balance { left: "$0.00".into(), used_percent },
        ..limit("prepaid", 0, A_WEEK)
    };

    assert_eq!(
        ids(Limits(&claude).used_up(NOW)),
        ["weekly_scoped/model/Fable", "weekly_scoped/surface/browser"],
        "the week goes on into credits, and a balance that gives no share is never taken to be spent"
    );
    assert_eq!(ids(Limits(&agy).used_up(NOW)), ["3p-weekly"]);
    assert!(ids(Limits(&claude).used_up(LATER)).is_empty());
    assert!(ids(Limits(&[balance(None)]).used_up(NOW)).is_empty());
    assert_eq!(ids(Limits(&[balance(Some(100))]).used_up(NOW)), ["prepaid"]);
}
