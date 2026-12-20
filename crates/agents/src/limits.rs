//! What adapters share of an account's limits: the two every agent names alike, and when a CLI that has to be asked
//! is asked.

use std::time::{Duration, Instant};

use protocol::model::limits::{A_WEEK, Amount, AtZero, Covers, FIVE_HOURS, Limit, Standing};

/// Asking takes a second or more, so a CLI is asked at most this often, while its agent works.
pub(crate) const GAP: Duration = Duration::from_mins(5);

/// Why an ask came back with no limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unsaid {
    /// A failure that may not come twice.
    ThisTime,
    /// The CLI doesn't know the request, or says its login has no limits to tell of, so it's never asked again.
    Ever,
}

/// When one process's CLI is next asked for its account's limits.
#[derive(Default)]
pub(crate) struct UsageWatch {
    last: Option<Instant>,
    asking: bool,
    never: bool,
    closed: bool,
}

impl UsageWatch {
    /// The CLI said by itself, which puts off asking as an answer does.
    pub(crate) fn heard(&mut self, now: Instant) {
        self.last = Some(now);
    }

    /// Whether to ask now, which the caller then does. With nothing said yet, a CLI that `may_say` by itself is left
    /// to, and any other is asked at once.
    pub(crate) fn begin(&mut self, may_say: bool, now: Instant) -> bool {
        if self.never || self.closed || self.asking {
            return false;
        }
        let due = self.last.map_or(!may_say, |at| now.duration_since(at) >= GAP);
        if due {
            self.asking = true;
            self.last = Some(now);
        }
        due
    }

    /// Whether to ask now however lately it was asked, which the caller then does. A turn's end is when a CLI that
    /// says nothing by itself knows what the turn spent. One still being asked stands for it, and the agent's next
    /// work then asks without waiting for the gap.
    pub(crate) fn begin_now(&mut self, now: Instant) -> bool {
        self.last = None;
        self.begin(false, now)
    }

    /// What the CLI answered, which may be no limits at all. `None` when it didn't answer, or once the process has
    /// exited.
    pub(crate) fn answered(&mut self, answer: Result<Vec<Limit>, Unsaid>) -> Option<Vec<Limit>> {
        self.asking = false;
        match answer {
            Ok(limits) => (!self.closed).then_some(limits),
            Err(unsaid) => {
                self.never |= unsaid == Unsaid::Ever;
                None
            }
        }
    }

    /// A new process may say by itself in its first turn, as the first did.
    pub(crate) fn relaunched(&mut self) {
        self.last = None;
    }

    pub(crate) fn never(&mut self) {
        self.never = true;
    }

    pub(crate) fn close(&mut self) {
        self.closed = true;
    }
}

/// The week is the one to go by, and five hours the one shown beside it.
pub(crate) fn standing_over(window_minutes: Option<u32>) -> Standing {
    match window_minutes {
        Some(A_WEEK) => Standing::Primary,
        Some(FIVE_HOURS) => Standing::Secondary,
        _ => Standing::Other,
    }
}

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
        standing: standing_over(Some(window_minutes)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn the_week() -> Vec<Limit> {
        of_the_account(A_WEEK, 4, None).into_iter().collect()
    }

    #[test]
    fn with_nothing_said_a_cli_that_may_say_by_itself_is_left_to_and_any_other_is_asked() {
        let mut watch = UsageWatch::default();
        let start = Instant::now();

        assert!(!watch.begin(true, start), "it may still say");
        assert!(watch.begin(false, start), "it won't");
    }

    #[test]
    fn the_clis_own_word_puts_off_asking_until_the_gap_has_passed() {
        let mut watch = UsageWatch::default();
        let start = Instant::now();
        watch.heard(start);

        assert!(!watch.begin(false, start), "just after it said");
        assert!(!watch.begin(true, start + GAP / 2));
        assert!(watch.begin(true, start + GAP), "five minutes on");
    }

    #[test]
    fn an_ask_puts_off_the_next_until_the_gap_has_passed_and_one_is_asked_at_a_time() {
        let mut watch = UsageWatch::default();
        let start = Instant::now();
        assert!(watch.begin(false, start));

        assert!(!watch.begin(false, start + GAP), "one ask at a time");
        watch.answered(Ok(the_week()));
        assert!(!watch.begin(false, start + GAP / 2), "too soon after the last");
        assert!(watch.begin(true, start + GAP));
    }

    #[test]
    fn asking_now_doesnt_wait_for_the_gap_and_still_asks_one_at_a_time() {
        let mut watch = UsageWatch::default();
        let start = Instant::now();
        assert!(watch.begin(false, start));

        assert!(!watch.begin_now(start), "one ask at a time");
        watch.answered(Ok(the_week()));
        assert!(watch.begin_now(start), "just after the last");
        watch.answered(Ok(the_week()));
        assert!(!watch.begin(false, start + GAP / 2), "and the next waits for the gap from it");
        watch.never();
        assert!(!watch.begin_now(start + GAP));
    }

    #[test]
    fn a_turn_that_ends_while_its_cli_is_being_asked_has_the_next_work_ask_at_once() {
        let mut watch = UsageWatch::default();
        let start = Instant::now();
        assert!(watch.begin(false, start));

        assert!(!watch.begin_now(start), "the one being asked stands for the turn's end");
        watch.answered(Ok(the_week()));

        assert!(watch.begin(false, start), "without waiting for the gap");
    }

    #[test]
    fn a_new_launch_is_left_to_say_by_itself_first() {
        let mut watch = UsageWatch::default();
        let start = Instant::now();
        watch.heard(start);

        watch.relaunched();

        assert!(!watch.begin(true, start), "its first turn may say");
        assert!(watch.begin(false, start), "and once it won't, it's asked");
    }

    #[test]
    fn an_answer_is_reported_even_with_no_limits_unless_the_process_has_exited() {
        let mut watch = UsageWatch::default();
        let start = Instant::now();
        watch.begin(false, start);

        assert_eq!(watch.answered(Ok(the_week())), Some(the_week()));
        assert_eq!(watch.answered(Ok(Vec::new())), Some(Vec::new()), "an account with none left to tell of");
        assert!(watch.begin(true, start + GAP), "which is asked again all the same");
        watch.close();
        assert_eq!(watch.answered(Ok(the_week())), None, "the ask that was on its way when the process exited");
        assert!(!watch.begin(false, start + GAP * 2));
    }

    #[test]
    fn only_a_cli_that_will_never_say_is_never_asked_again() {
        let start = Instant::now();
        let mut failed = UsageWatch::default();
        let mut unknown = UsageWatch::default();
        let mut told = UsageWatch::default();
        failed.begin(false, start);
        unknown.begin(false, start);
        told.never();

        assert_eq!(failed.answered(Err(Unsaid::ThisTime)), None);
        assert_eq!(unknown.answered(Err(Unsaid::Ever)), None);

        assert!(failed.begin(true, start + GAP), "a failure that may not come twice");
        assert!(!unknown.begin(false, start + GAP));
        assert!(!told.begin(false, start), "one known beforehand not to say");
    }

    #[test]
    fn five_hours_and_seven_days_are_the_accounts_and_no_other_window_is_named() {
        let week = of_the_account(A_WEEK, 40, Some(9)).unwrap();

        assert_eq!((week.id.as_str(), week.window_minutes, week.resets_at_ms), ("seven_days", Some(A_WEEK), Some(9)));
        assert_eq!((week.left_percent(), &week.covers, week.at_zero), (Some(60), &Covers::Account, AtZero::Stops));
        assert_eq!((&week.label, &week.group, week.heard_at_ms), (&None, &None, None));
        let five_hours = of_the_account(FIVE_HOURS, 40, None).unwrap();
        assert_eq!((five_hours.id.as_str(), five_hours.standing), ("five_hours", Standing::Secondary));
        assert_eq!(week.standing, Standing::Primary);
        assert_eq!(of_the_account(24 * 60, 40, None), None, "a day");
    }
}
