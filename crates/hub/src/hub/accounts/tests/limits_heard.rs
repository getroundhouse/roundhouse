use protocol::model::limits::{A_WEEK, Covers, FIVE_HOURS, Limit};
use protocol::model::{LimitWindow, ModelLabel, UsageLimit};

use super::super::limits_heard::{from_fixed_windows, merged};

/// A kept limit as a worker of protocol 6 would say it over the fixed windows, for a test to compare with what it
/// had the hub hear.
pub(super) fn in_fixed_windows(limit: &Limit) -> Option<UsageLimit> {
    let (window, model) = match (&limit.covers, limit.window_minutes, &limit.label) {
        (Covers::Account, Some(FIVE_HOURS), _) => (LimitWindow::FiveHours, None),
        (Covers::Account, Some(A_WEEK), _) => (LimitWindow::SevenDays, None),
        (Covers::Models { .. } | Covers::Other, Some(A_WEEK), Some(label)) => {
            (LimitWindow::ModelSevenDays, Some(ModelLabel::new(label.as_str())))
        }
        _ => return None,
    };
    Some(UsageLimit {
        window,
        model,
        used_percent: 100 - limit.left_percent()?,
        resets_at_ms: limit.resets_at_ms,
        heard_at_ms: limit.heard_at_ms,
    })
}

fn limit(window: LimitWindow, model: Option<&str>, used_percent: u8, heard_at_ms: Option<i64>) -> UsageLimit {
    UsageLimit { window, model: model.map(ModelLabel::new), used_percent, resets_at_ms: Some(9_000), heard_at_ms }
}

/// Its window, its model, how much is used, and when that was heard.
type Kept<'a> = (LimitWindow, Option<&'a str>, u8, Option<i64>);

/// What it's of, what's heard, whether that's every model's week, when it's heard, and what's kept then.
type Case<'a> = (&'a str, Vec<UsageLimit>, bool, i64, Vec<Kept<'a>>);

fn kept(limits: &[UsageLimit]) -> Vec<Kept<'_>> {
    let each = limits.iter().map(|limit| {
        (limit.window, limit.model.as_ref().map(ModelLabel::as_str), limit.used_percent, limit.heard_at_ms)
    });
    each.collect()
}

/// Each said over the fixed windows, as a worker of protocol 6 says them, and read back the same way.
fn merged_in_fixed_windows(
    held: Option<&[UsageLimit]>,
    heard: &[UsageLimit],
    every_models_week: bool,
    heard_at_ms: i64,
) -> Vec<UsageLimit> {
    let said = |limits: &[UsageLimit]| limits.iter().filter_map(from_fixed_windows).collect::<Vec<_>>();
    let held = held.map(said);
    let merged = merged(held.as_deref(), &said(heard), every_models_week, heard_at_ms);
    merged.iter().filter_map(in_fixed_windows).collect()
}

#[test]
fn each_window_and_each_models_week_is_kept_by_itself_as_it_was_last_heard() {
    use LimitWindow::{FiveHours, ModelSevenDays, SevenDays, Unknown};
    let week = |used, at| limit(SevenDays, None, used, Some(at));
    let held = vec![week(4, 100), limit(ModelSevenDays, Some("Fable"), 30, Some(100))];
    let cases: Vec<Case<'_>> = vec![
        (
            "hearing of one window leaves the other, and the shortest comes first",
            vec![limit(FiveHours, None, 50, None)],
            false,
            200,
            vec![
                (FiveHours, None, 50, Some(200)),
                (SevenDays, None, 4, Some(100)),
                (ModelSevenDays, Some("Fable"), 30, Some(100)),
            ],
        ),
        (
            "a model's week is kept by its model, trimmed, and one that doesn't say whose isn't",
            vec![limit(ModelSevenDays, Some(" Fable "), 60, None), limit(ModelSevenDays, None, 1, None)],
            false,
            200,
            vec![(SevenDays, None, 4, Some(100)), (ModelSevenDays, Some("Fable"), 60, Some(200))],
        ),
        (
            "every model's week forgets one heard earlier that isn't among them",
            vec![limit(ModelSevenDays, Some("Opus"), 5, None)],
            true,
            200,
            vec![(SevenDays, None, 4, Some(100)), (ModelSevenDays, Some("Opus"), 5, Some(200))],
        ),
        (
            "what doesn't say it's every model's week forgets none",
            vec![limit(ModelSevenDays, Some("Opus"), 5, None)],
            false,
            200,
            vec![
                (SevenDays, None, 4, Some(100)),
                (ModelSevenDays, Some("Fable"), 30, Some(100)),
                (ModelSevenDays, Some("Opus"), 5, Some(200)),
            ],
        ),
        (
            "what was heard earlier never replaces what was heard later, and a model's week heard later stays",
            vec![week(9, 0)],
            true,
            50,
            vec![(SevenDays, None, 4, Some(100)), (ModelSevenDays, Some("Fable"), 30, Some(100))],
        ),
        (
            "a window with no name here isn't kept, and a week that says a model is kept with no model",
            vec![limit(Unknown, None, 9, None), limit(SevenDays, Some("Fable"), 7, None)],
            false,
            200,
            vec![(SevenDays, None, 7, Some(200)), (ModelSevenDays, Some("Fable"), 30, Some(100))],
        ),
    ];

    for (case, heard, every_models_week, heard_at_ms, expected) in cases {
        let merged = merged_in_fixed_windows(Some(&held), &heard, every_models_week, heard_at_ms);
        assert_eq!(kept(&merged), expected, "{case}");
    }
}

#[test]
fn a_first_hearing_is_kept_as_heard() {
    let week = limit(LimitWindow::SevenDays, None, 4, Some(0));

    let kept_first = merged_in_fixed_windows(None, &[week], false, 100);

    assert_eq!(kept(&kept_first), [(LimitWindow::SevenDays, None, 4, Some(100))]);
}

#[test]
fn two_limits_over_the_same_window_are_kept_apart_by_their_ids() {
    use protocol::fixtures::limits::share;

    let of = |group: &str, used_percent| Limit {
        id: format!("{group}/week").into(),
        group: Some(group.to_string()),
        covers: Covers::Other,
        ..share(A_WEEK, used_percent, 9_000)
    };
    let held = merged(None, &[of("Fast models", 10), of("Slow models", 20)], false, 100);

    let kept = merged(Some(&held), &[of("Slow models", 80)], false, 200);

    let heard_at = |limit: Limit, at_ms| Limit { heard_at_ms: Some(at_ms), ..limit };
    assert_eq!(kept, [heard_at(of("Fast models", 10), 100), heard_at(of("Slow models", 80), 200)]);
}
