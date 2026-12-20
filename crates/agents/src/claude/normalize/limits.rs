use protocol::event::EventBody;
use protocol::model::limits::{A_WEEK, FIVE_HOURS, Limit};
use serde_json::Value;

use super::{Parsed, str_of};

/// Limits go to the hub outside the log, since they're the account's and the hub keeps only the newest.
pub(super) fn rate_limit_event(value: &Value) -> Parsed {
    let limits = limits(value.get("rate_limit_info").unwrap_or(&Value::Null));
    if limits.is_empty() {
        return Parsed::Event(EventBody::AgentOther { kind: "rate_limit_event".to_string(), subagent: None });
    }
    Parsed::Limits(limits)
}

/// Shortest first. A model's own week, such as `seven_day_overage_included`, is left out, since the line names no
/// model and `get_usage` says whose it is.
fn limits(info: &Value) -> Vec<Limit> {
    let mut limits: Vec<Limit> = match info.get("unifiedWindows").and_then(Value::as_object) {
        Some(windows) => windows.iter().filter_map(|(name, window)| limit(name, window)).collect(),
        None => str_of(info, "rateLimitType").and_then(|name| limit(name, info)).into_iter().collect(),
    };
    limits.sort_by_key(|limit| limit.window_minutes);
    limits
}

fn limit(name: &str, window: &Value) -> Option<Limit> {
    let minutes = window_named(name)?;
    let share = window.get("utilization")?.as_f64()?;
    let resets_at_ms = window.get("resetsAt").and_then(Value::as_i64).map(|s| s.saturating_mul(1000));
    // A share from 0 to 1, unlike the whole percent `get_usage` answers with.
    crate::limits::of_the_account(minutes, whole_percent(share * 100.0), resets_at_ms)
}

/// In minutes.
pub(in crate::claude) fn window_named(name: &str) -> Option<u32> {
    match name {
        "five_hour" => Some(FIVE_HOURS),
        "seven_day" => Some(A_WEEK),
        _ => None,
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0 to 100 first, and a percent that isn't a number reads as none used"
)]
pub(in crate::claude) fn whole_percent(used: f64) -> u8 {
    if used.is_nan() {
        return 0;
    }
    used.round().clamp(0.0, 100.0) as u8
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Which it is, how much of it is used, and when it starts again.
    fn said(limits: &[Limit]) -> Vec<(&str, Option<u8>, Option<i64>)> {
        let each = limits
            .iter()
            .map(|limit| (limit.id.as_str(), limit.left_percent().map(|left| 100 - left), limit.resets_at_ms));
        each.collect()
    }

    #[test]
    fn every_window_the_line_names_is_a_limit_shortest_first() {
        let info = json!({
            "status": "allowed", "resetsAt": 1_794_891_600, "rateLimitType": "seven_day",
            "unifiedWindows": {
                "seven_day": {"utilization": 0.04, "resetsAt": 1_794_891_600, "status": "allowed"},
                "seven_day_overage_included": {"utilization": 0.75, "resetsAt": 1_794_800_000, "status": "allowed_warning"},
                "five_hour": {"utilization": 0.615, "resetsAt": 1_794_300_000, "status": "allowed"},
            },
        });

        assert_eq!(
            said(&limits(&info)),
            [("five_hours", Some(62), Some(1_794_300_000_000)), ("seven_days", Some(4), Some(1_794_891_600_000))]
        );
    }

    #[test]
    fn a_line_with_one_window_and_no_list_gives_that_one() {
        let info = json!({"status": "allowed", "rateLimitType": "five_hour", "utilization": 1.3, "resetsAt": 10});

        assert_eq!(said(&limits(&info)), [("five_hours", Some(100), Some(10_000))]);
    }

    #[test]
    fn a_line_that_doesnt_say_how_much_is_used_gives_no_limit_and_is_only_logged() {
        let line =
            json!({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed", "rateLimitType": "seven_day"}});

        assert_eq!(
            rate_limit_event(&line),
            Parsed::Event(EventBody::AgentOther { kind: "rate_limit_event".to_string(), subagent: None })
        );
        assert_eq!(limits(&json!({"unifiedWindows": {"thirty_day": {"utilization": 0.5}}})), []);
    }

    #[test]
    fn a_line_with_limits_is_the_limits_it_names() {
        let line = json!({"type": "rate_limit_event", "rate_limit_info": {
            "unifiedWindows": {"seven_day": {"utilization": 0.04, "resetsAt": 1_794_891_600}},
        }});

        let Parsed::Limits(limits) = rate_limit_event(&line) else { panic!("not limits") };
        assert_eq!(said(&limits), [("seven_days", Some(4), Some(1_794_891_600_000))]);
    }
}
