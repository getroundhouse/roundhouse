//! The limits an account has under more than one agent, which each adapter names alike.

use protocol::model::limits::{A_WEEK, Amount, AtZero, Covers, FIVE_HOURS, Limit};

/// A share of all the account does over five hours or seven days. `None` for any other window, which has no ID here
/// to tell it from another by.
pub(crate) fn of_the_account(window_minutes: u32, used_percent: u8, resets_at_ms: Option<i64>) -> Option<Limit> {
    let id = match window_minutes {
        FIVE_HOURS => "five_hours",
        A_WEEK => "seven_days",
        _ => return None,
    };
    Some(Limit {
        id: id.into(),
        label: None,
        group: None,
        amount: Amount::Share { used_percent },
        window_minutes: Some(window_minutes),
        resets_at_ms,
        covers: Covers::Account,
        at_zero: AtZero::Stops,
        heard_at_ms: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_hours_and_seven_days_are_the_accounts_and_no_other_window_is_named() {
        let week = of_the_account(A_WEEK, 40, Some(9)).unwrap();

        assert_eq!((week.id.as_str(), week.window_minutes, week.resets_at_ms), ("seven_days", Some(A_WEEK), Some(9)));
        assert_eq!((week.left_percent(), &week.covers, week.at_zero), (Some(60), &Covers::Account, AtZero::Stops));
        assert_eq!((&week.label, &week.group, week.heard_at_ms), (&None, &None, None));
        assert_eq!(of_the_account(FIVE_HOURS, 40, None).unwrap().id.as_str(), "five_hours");
        assert_eq!(of_the_account(24 * 60, 40, None), None, "a day");
    }
}
