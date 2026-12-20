//! `docs/reference/claude-cli.md` has how `get_usage` behaves.

use jiff::Timestamp;
use protocol::model::limits::{A_WEEK, Covers, Limit, Standing};
use serde_json::Value;
use tracing::debug;

use super::normalize::{whole_percent, window_named};

/// Shortest window first, and models' weeks by their models. Empty for an account with no limits to tell of, such as a
/// login with an API key.
pub fn usage_limits(reply: &Value) -> Vec<Limit> {
    if reply.get("rate_limits_available").and_then(Value::as_bool) == Some(false) {
        return Vec::new();
    }
    let Some(rate_limits) = reply.get("rate_limits") else { return Vec::new() };
    // The reply names every window it knows of, with `null` for one this account doesn't have.
    let windows = rate_limits.as_object().into_iter().flatten().filter_map(|(name, said)| limit(name, said));
    // And has the usage endpoint's own rows, where each model's own week is one, saying whose.
    let rows = rate_limits.get("limits").and_then(Value::as_array).into_iter().flatten();
    let mut limits: Vec<Limit> = windows.chain(rows.filter_map(models_week)).collect();
    // Two rows of one model's week would be one limit, and the more used is the one that stops it first.
    limits.sort_by(|a, b| in_order(a).cmp(&in_order(b)));
    limits.dedup_by(|later, kept| later.id == kept.id);
    limits
}

/// The account's before a model's, and of two with one label, the one with less left.
fn in_order(limit: &Limit) -> (Option<u32>, &Option<String>, Option<u8>) {
    (limit.window_minutes, &limit.label, limit.left_percent())
}

/// True when the reply has the usage endpoint's rows, even with none of them a model's, since it names every window
/// too. A CLI that doesn't pass the rows on says nothing of the models' weeks it leaves out.
pub fn lists_every_limit(reply: &Value) -> bool {
    reply.pointer("/rate_limits/limits").is_some_and(Value::is_array)
}

fn limit(name: &str, said: &Value) -> Option<Limit> {
    let used_percent = whole_percent(said.get("utilization")?.as_f64()?);
    crate::limits::of_the_account(window_named(name)?, used_percent, resets_at_ms(said))
}

/// The heading a model's week is listed under.
const MODELS_WEEKS: &str = "Weekly by model";

/// The schema of the CLI's `/usage` says a row is told by its `kind`, never by its label, and shown as it comes, so a
/// new model's week needs no new build. A `weekly_all` row says what the reply's `seven_day` does.
fn models_week(row: &Value) -> Option<Limit> {
    if row.get("kind").and_then(Value::as_str) != Some("weekly_scoped") {
        return None;
    }
    let of_a_surface = row.pointer("/scope/surface").is_some_and(|surface| !surface.is_null());
    let label = row.pointer("/scope/model/display_name").and_then(Value::as_str).map(str::trim);
    let Some(label) = label.filter(|label| !label.is_empty() && !of_a_surface) else {
        let scope = row.get("scope").unwrap_or(&Value::Null);
        debug!(name: "claude.usage_week_skipped", %scope, "get_usage has a week scoped to no one model");
        return None;
    };
    let used_percent = whole_percent(row.get("percent")?.as_f64()?);
    // The row has only the model's label, which no chat can be matched to, so it covers something else.
    Some(Limit {
        id: format!("seven_days/{label}").into(),
        label: Some(label.to_string()),
        group: Some(MODELS_WEEKS.to_string()),
        covers: Covers::Other,
        standing: Standing::Other,
        ..crate::limits::of_the_account(A_WEEK, used_percent, resets_at_ms(row))?
    })
}

fn resets_at_ms(said: &Value) -> Option<i64> {
    let at: Timestamp = said.get("resets_at")?.as_str()?.parse().ok()?;
    Some(at.as_millisecond())
}

#[cfg(test)]
mod tests {
    use protocol::model::limits::FIVE_HOURS;
    use serde_json::json;

    use super::*;

    fn reply(rate_limits: &Value) -> Value {
        json!({
            "session": {"total_cost_usd": 0.02, "model_usage": {}},
            "subscription_type": "max",
            "rate_limits_available": true,
            "rate_limits": rate_limits,
            "behaviors": {"day": {"request_count": 3, "session_count": 1}},
        })
    }

    #[test]
    fn a_reply_gives_how_much_is_used_of_each_window_and_when_it_starts_again() {
        let reply = reply(&json!({
            "seven_day": {"utilization": 4, "resets_at": "2100-01-01T00:00:00.000000+00:00", "limit_dollars": null},
            "five_hour": {"utilization": 61, "resets_at": "2100-01-01T02:30:00+02:00"},
            "seven_day_opus": null,
            "model_scoped": [{"display_name": "Fable", "utilization": 9, "resets_at": "2100-01-01T00:00:00Z"}],
        }));

        assert_eq!(
            usage_limits(&reply),
            [
                crate::limits::of_the_account(FIVE_HOURS, 61, Some(4_102_446_600_000)).unwrap(),
                crate::limits::of_the_account(A_WEEK, 4, Some(4_102_444_800_000)).unwrap(),
            ]
        );
    }

    #[test]
    fn each_models_own_week_is_a_row_told_by_its_kind_and_named_by_the_models_label() {
        let row = |kind: &str, percent, scope: Value| {
            json!({"kind": kind, "group": "weekly", "percent": percent, "resets_at": "2100-01-01T00:00:00Z",
                "scope": scope, "severity": "normal", "is_active": false})
        };
        let model = |label: &str| json!({"model": {"display_name": label, "id": null}, "surface": null});
        let reply = reply(&json!({
            "seven_day": {"utilization": 4, "resets_at": null},
            "limits": [
                row("weekly_all", 4, Value::Null),
                row("weekly_scoped", 88, model(" Fable 5.1 ")),
                row("weekly_scoped", 30, model("Opus")),
                row("weekly_scoped", 50, json!({"model": null, "surface": {"display_name": "Claude Code"}})),
                row("weekly_scoped", 60, model("")),
                row("session", 70, model("Opus")),
                row("weekly_scoped", 40, json!({"model": {"display_name": "Opus"}, "surface": {"display_name": "Web"}})),
                // The same model's week twice, of which the more used is kept.
                row("weekly_scoped", 20, model("Opus")),
            ],
        }));

        let limits = usage_limits(&reply);

        let said: Vec<_> = (limits.iter())
            .map(|limit| (limit.id.as_str(), limit.label.as_deref(), limit.left_percent(), &limit.covers))
            .collect();
        assert_eq!(
            said,
            [
                ("seven_days", None, Some(96), &Covers::Account),
                ("seven_days/Fable 5.1", Some("Fable 5.1"), Some(12), &Covers::Other),
                ("seven_days/Opus", Some("Opus"), Some(70), &Covers::Other),
            ]
        );
        assert_eq!((limits[1].window_minutes, limits[1].resets_at_ms), (Some(A_WEEK), Some(4_102_444_800_000)));
        let standing: Vec<_> = limits.iter().map(|limit| (limit.standing, limit.group.as_deref())).collect();
        let a_models = (Standing::Other, Some("Weekly by model"));
        assert_eq!(standing, [(Standing::Primary, None), a_models, a_models], "only the account's week is primary");
    }

    #[test]
    fn a_reply_with_the_endpoints_rows_lists_every_limit_even_with_none_and_one_without_them_doesnt() {
        assert!(lists_every_limit(&reply(&json!({"seven_day": null, "limits": []}))));
        assert!(!lists_every_limit(&reply(&json!({"seven_day": {"utilization": 4, "resets_at": null}}))));
        assert!(!lists_every_limit(&reply(&json!({"limits": null}))), "no rows at all, as the schema has it");
        assert!(!lists_every_limit(&json!({})));
    }

    #[test]
    fn a_window_the_account_doesnt_have_is_left_out() {
        let reply = reply(&json!({"five_hour": null, "seven_day": {"utilization": 4, "resets_at": null}}));

        let limits = usage_limits(&reply);

        assert_eq!(
            limits.iter().map(|limit| (limit.id.as_str(), limit.resets_at_ms)).collect::<Vec<_>>(),
            [("seven_days", None)]
        );
    }

    #[test]
    fn a_reply_that_says_the_account_has_no_limits_to_tell_of_or_nothing_of_them_gives_none() {
        let none = [
            (
                "one that says the account has none to tell of",
                json!({"rate_limits_available": false, "rate_limits": {"seven_day": {"utilization": 4}}}),
            ),
            ("one that says nothing", json!({})),
            ("a use that isn't a number", reply(&json!({"seven_day": {"utilization": "most"}}))),
            ("a window with no name here", reply(&json!({"thirty_day": {"utilization": 4}}))),
        ];

        for (case, reply) in none {
            assert_eq!(usage_limits(&reply), [], "{case}");
        }
    }

    #[test]
    fn more_than_all_of_a_limit_reads_as_all_of_it() {
        let reply = reply(&json!({"seven_day": {"utilization": 130.4}}));

        assert_eq!(usage_limits(&reply)[0].left_percent(), Some(0));
    }
}
