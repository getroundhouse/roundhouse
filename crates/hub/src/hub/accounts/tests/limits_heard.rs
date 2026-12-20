use protocol::fixtures::limits::{models_week, share};
use protocol::model::limits::{A_WEEK, Covers, FIVE_HOURS, Limit};

use super::super::limits_heard::{LimitsTold, merged};

const RESETS_AT_MS: i64 = 9_000;

fn week(used_percent: u8) -> Limit {
    share(A_WEEK, used_percent, RESETS_AT_MS)
}

fn of(model: &str, used_percent: u8) -> Limit {
    models_week(model, used_percent, RESETS_AT_MS)
}

fn heard_at(limit: Limit, at_ms: i64) -> Limit {
    Limit { heard_at_ms: Some(at_ms), ..limit }
}

/// What it's of, what's heard, whether that's every limit the account has, when it's heard, and what's kept then.
type Case<'a> = (&'a str, Vec<Limit>, bool, i64, Vec<Limit>);

#[test]
fn each_limit_is_kept_by_itself_as_it_was_last_heard() {
    let held = vec![heard_at(week(4), 100), heard_at(of("Fable", 30), 100)];
    let five_hours = share(FIVE_HOURS, 50, RESETS_AT_MS);
    let cases: Vec<Case<'_>> = vec![
        (
            "hearing of one limit leaves the others, and the shortest comes first",
            vec![five_hours.clone()],
            false,
            200,
            vec![heard_at(five_hours.clone(), 200), heard_at(week(4), 100), heard_at(of("Fable", 30), 100)],
        ),
        (
            "what's complete forgets every limit heard earlier that isn't in it, the account's week among them",
            vec![of("Opus", 5)],
            true,
            200,
            vec![heard_at(of("Opus", 5), 200)],
        ),
        ("what's complete and names no limit forgets them all", Vec::new(), true, 200, Vec::new()),
        (
            "what isn't complete forgets none",
            vec![of("Opus", 5)],
            false,
            200,
            vec![heard_at(week(4), 100), heard_at(of("Fable", 30), 100), heard_at(of("Opus", 5), 200)],
        ),
        (
            "what was heard earlier never replaces what was heard later, and a model's week heard later stays",
            vec![week(9)],
            true,
            50,
            vec![heard_at(week(4), 100), heard_at(of("Fable", 30), 100)],
        ),
    ];

    for (case, limits, complete, heard_at_ms, expected) in cases {
        let told = LimitsTold { limits, complete, gone: Vec::new() };
        assert_eq!(merged(Some(&held), &told, heard_at_ms), expected, "{case}");
    }
}

#[test]
fn a_limit_the_agent_says_has_gone_is_forgotten_alone_unless_another_heard_of_it_later() {
    let held = vec![heard_at(week(4), 100), heard_at(of("Fable", 30), 300)];
    let gone = |id: &str| LimitsTold { gone: vec![id.into()], ..LimitsTold::default() };

    assert_eq!(merged(Some(&held), &gone(week(4).id.as_str()), 200), [heard_at(of("Fable", 30), 300)]);
    assert_eq!(merged(Some(&held), &gone(of("Fable", 30).id.as_str()), 200), held, "heard since");
    assert_eq!(merged(Some(&held), &gone("credits"), 200), held, "one it never had");
    assert_eq!(merged(None, &gone(week(4).id.as_str()), 200), []);
}

#[test]
fn a_first_hearing_is_kept_as_heard() {
    assert_eq!(merged(None, &LimitsTold::some(vec![week(4)]), 100), [heard_at(week(4), 100)]);
}

#[test]
fn two_limits_over_the_same_window_are_kept_apart_by_their_ids() {
    let of = |group: &str, used_percent| Limit {
        id: format!("{group}/week").into(),
        group: Some(group.to_string()),
        covers: Covers::Other,
        ..week(used_percent)
    };
    let held = merged(None, &LimitsTold::some(vec![of("Fast models", 10), of("Slow models", 20)]), 100);

    let kept = merged(Some(&held), &LimitsTold::some(vec![of("Slow models", 80)]), 200);

    assert_eq!(kept, [heard_at(of("Fast models", 10), 100), heard_at(of("Slow models", 80), 200)]);
}
