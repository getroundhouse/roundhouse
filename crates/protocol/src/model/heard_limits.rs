use super::{LimitWindow, Reserve, UsageLimit};

/// What any agent under an account last heard of its usage limits, shortest window first. The hub places chats by
/// these rules and every client says them by them, so they agree.
// Goes at client protocol 7. Only 6 reads limits from the records feed, and `limits::Limits` has the same rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeardLimits<'a>(pub &'a [UsageLimit]);

impl<'a> HeardLimits<'a> {
    /// `None` until an agent has heard it, and once the week has started again, by the clock of whoever asks.
    pub fn week(self, now_ms: i64) -> Option<&'a UsageLimit> {
        self.0
            .iter()
            .find(|limit| limit.window == LimitWindow::SevenDays)
            .filter(|week| week.resets_at_ms.is_none_or(|at_ms| at_ms > now_ms))
    }

    pub fn used_up(self, now_ms: i64) -> impl Iterator<Item = &'a UsageLimit> {
        let current = move |limit: &&UsageLimit| limit.resets_at_ms.is_none_or(|at_ms| at_ms > now_ms);
        self.0.iter().filter(current).filter(|limit| limit.left_percent() == 0)
    }

    /// Never, for an account that reserves none, or whose week nobody has heard.
    pub fn in_reserve(self, reserve: Option<Reserve>, now_ms: i64) -> bool {
        match (reserve, self.week(now_ms)) {
            (Some(reserve), Some(week)) => reserve.reached_at(week.left_percent()),
            _ => false,
        }
    }
}
