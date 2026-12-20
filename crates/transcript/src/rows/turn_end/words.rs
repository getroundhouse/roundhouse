use gpui_kit::App;

pub(super) struct Moment {
    date: String,
    time: String,
    whole: String,
}

impl Moment {
    /// `None` for a time too far off to say.
    pub(super) fn at(at_ms: i64, cx: &App) -> Option<Self> {
        let (date, time) = (look::date(at_ms, cx)?, look::time_of_day(at_ms, cx)?);
        Some(Moment { date, time, whole: look::date_and_time(at_ms, cx)? })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Times {
    /// The day, said once when it started and ended on one day. Each row says its own otherwise.
    pub(crate) day: Option<String>,
    pub(crate) rows: Vec<(&'static str, String)>,
}

/// On one day, the day is said once and the rows say times, and across midnight each row says its whole date.
pub(super) fn times(started: Option<&Moment>, ended: &Moment, took: Option<String>) -> Times {
    let one_day = started.is_none_or(|started| started.date == ended.date);
    let said = |at: &Moment| if one_day { at.time.clone() } else { at.whole.clone() };
    let rows = started.map(|started| ("Started", said(started))).into_iter().chain([("Ended", said(ended))]);
    Times { day: one_day.then(|| ended.date.clone()), rows: rows.chain(took.map(|took| ("Duration", took))).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(date: &str, time: &str) -> Moment {
        Moment { date: date.to_string(), time: time.to_string(), whole: format!("{date}, {time}") }
    }

    fn rows(rows: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
        rows.iter().map(|(name, said)| (*name, (*said).to_string())).collect()
    }

    #[test]
    fn a_turn_on_one_day_says_the_day_once_and_its_times_in_rows() {
        let (started, ended) = (moment("Nov 1, 2026", "2:13 PM"), moment("Nov 1, 2026", "2:15 PM"));

        let times = times(Some(&started), &ended, Some("1m, 48s".to_string()));

        assert_eq!(times.day.as_deref(), Some("Nov 1, 2026"));
        assert_eq!(times.rows, rows(&[("Started", "2:13 PM"), ("Ended", "2:15 PM"), ("Duration", "1m, 48s")]));
    }

    #[test]
    fn a_turn_across_midnight_says_each_end_s_whole_date() {
        let (started, ended) = (moment("Oct 31, 2026", "11:57 PM"), moment("Nov 1, 2026", "12:04 AM"));

        let times = times(Some(&started), &ended, Some("7m, 0s".to_string()));

        assert_eq!(times.day, None);
        let said = [("Started", "Oct 31, 2026, 11:57 PM"), ("Ended", "Nov 1, 2026, 12:04 AM"), ("Duration", "7m, 0s")];
        assert_eq!(times.rows, rows(&said));
    }

    #[test]
    fn a_turn_whose_end_doesnt_say_when_it_started_says_when_it_ended() {
        let times = times(None, &moment("Nov 1, 2026", "2:15 PM"), Some("1m, 40s".to_string()));
        assert_eq!(times.day.as_deref(), Some("Nov 1, 2026"));
        assert_eq!(times.rows, rows(&[("Ended", "2:15 PM"), ("Duration", "1m, 40s")]));

        let untimed = super::times(None, &moment("Nov 1, 2026", "2:15 PM"), None);
        assert_eq!(untimed.rows, rows(&[("Ended", "2:15 PM")]), "one that doesn't say how long it took either");
    }
}
