use std::time::Instant;

use gpui_kit::{App, Global};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

use super::system_zone::system_zone;

struct Started(Instant);

impl Global for Started {}

struct Still {
    pub(super) at_ms: i64,
}

impl Global for Still {}

pub(crate) fn moving(cx: &App) -> bool {
    !cx.reduce_motion()
}

pub(crate) fn start(cx: &mut App) {
    if !cx.has_global::<Started>() {
        let now = cx.background_executor().now();
        cx.set_global(Started(now));
    }
}

/// Seconds by the app's clock, which moves only as a test or a clip moves it in one. In an app that hasn't started it,
/// such as a test that doesn't apply the look, no time has passed.
pub(crate) fn elapsed(cx: &App) -> f64 {
    cx.try_global::<Started>()
        .map_or(0.0, |Started(at)| cx.background_executor().now().saturating_duration_since(*at).as_secs_f64())
}

/// In milliseconds since the Unix epoch. In pictures it's the moment they hold.
pub fn now_ms(cx: &App) -> i64 {
    cx.try_global::<Still>().map_or_else(|| Timestamp::now().as_millisecond(), |still| still.at_ms)
}

/// With the offset it had then, so a time from before a change to daylight saving reads as the clock did. In pictures
/// it's in UTC. `None` for a time too far off to say.
pub fn local_time(at_ms: i64, cx: &App) -> Option<ZonedDateTime> {
    Some(Timestamp::from_millisecond(at_ms).ok()?.to_zoned_datetime(zone(cx)))
}

/// The same local times when Find counts on a background thread as when the window draws them.
#[derive(Clone)]
pub struct LocalClock(TimeZone);

pub fn local_clock(cx: &App) -> LocalClock {
    LocalClock(zone(cx))
}

impl LocalClock {
    pub fn time_with_seconds(&self, at_ms: i64) -> String {
        Timestamp::from_millisecond(at_ms).map_or_else(
            |_| "Unknown".into(),
            |at| at.to_zoned_datetime(self.0.clone()).strftime("%H:%M:%S").to_string(),
        )
    }
}

fn zone(cx: &App) -> TimeZone {
    if cx.has_global::<Still>() { TimeZone::UTC } else { system_zone() }
}

/// By the calendar in the local time zone, so late one evening and early the next morning are a day apart. Less than
/// nothing when `to_ms` is the earlier. `None` for a time too far off to say.
pub fn days_apart(from_ms: i64, to_ms: i64, cx: &App) -> Option<i64> {
    let (from, to) = (local_time(from_ms, cx)?.date(), local_time(to_ms, cx)?.date());
    Some(i64::from((to - from).get_days()))
}

/// A month from the 15th to the 15th of the next, and none from the 1st to the 31st. Less than nothing when `to_ms` is
/// the earlier. `None` for a time too far off to say.
pub fn months_apart(from_ms: i64, to_ms: i64, cx: &App) -> Option<i64> {
    Some(months_between(local_time(from_ms, cx)?.date(), local_time(to_ms, cx)?.date()))
}

/// At midnight, or the first moment after it where daylight saving skips midnight. `None` for a time too far off to
/// say.
pub fn next_day_at_ms(at_ms: i64, cx: &App) -> Option<i64> {
    let at = local_time(at_ms, cx)?;
    start_of(at.date().tomorrow().ok()?, at.time_zone())
}

/// A month ends on the same day of the month as it started, or on the last of a month too short to have that day, so
/// from Jan 31 it's a month on Feb 28.
pub(super) fn months_between(from: Date, to: Date) -> i64 {
    if to < from {
        return -months_between(to, from);
    }
    let months = i64::from(to.year() - from.year()) * 12 + i64::from(to.month()) - i64::from(from.month());
    let short = to.day() < from.day() && to.day() < to.days_in_month();
    if short { months - 1 } else { months }
}

/// The first of the two midnights where the clock goes back over midnight, and the end of the gap where it skips
/// midnight, as jiff's compatible reading does. `None` for a day too far off to say.
pub(super) fn start_of(day: Date, zone: &TimeZone) -> Option<i64> {
    Some(day.to_zoned_datetime(zone.clone()).ok()?.timestamp().as_millisecond())
}

/// With only as much of the day as it takes to tell: none today, the day of the week within a week either way, and the
/// date beyond that. `None` for a time too far off to say.
pub fn day_and_time(at_ms: i64, cx: &App) -> Option<String> {
    Some(day_and_time_from(&local_time(at_ms, cx)?, &local_time(now_ms(cx), cx)?))
}

/// `None` for a time too far off to say.
pub fn date(at_ms: i64, cx: &App) -> Option<String> {
    Some(date_of(&local_time(at_ms, cx)?))
}

/// By the clock it had then. `None` for a time too far off to say.
pub fn time_of_day(at_ms: i64, cx: &App) -> Option<String> {
    Some(time_of(&local_time(at_ms, cx)?))
}

/// `None` for a time too far off to say.
pub fn date_and_time(at_ms: i64, cx: &App) -> Option<String> {
    Some(date_and_time_of(&local_time(at_ms, cx)?))
}

pub(super) fn date_of(at: &ZonedDateTime) -> String {
    at.strftime("%b %-d, %Y").to_string()
}

pub(super) fn time_of(at: &ZonedDateTime) -> String {
    at.strftime("%-I:%M %p").to_string()
}

pub(super) fn date_and_time_of(at: &ZonedDateTime) -> String {
    format!("{}, {}", date_of(at), time_of(at))
}

/// Each in the local time zone as it was at that moment.
pub(super) fn day_and_time_from(at: &ZonedDateTime, now: &ZonedDateTime) -> String {
    let days_apart = (now.date() - at.date()).get_days().abs();
    let day = match days_apart {
        0 => return time_of(at),
        1..7 => "%a",
        _ if at.year() == now.year() => "%b %-d",
        _ => return date_and_time_of(at),
    };
    format!("{} {}", at.strftime(day), time_of(at))
}

/// Holds what's drawn still, by turning Reduce Motion on and holding the time at `at_ms`. Marks stay where they are,
/// and anything else shows as it ends. It's for a picture that has to come out the same each time it's drawn, such as
/// a test's or a design board's.
pub fn hold_still(at_ms: i64, cx: &mut App) {
    cx.set_reduce_motion(true);
    cx.set_global(Still { at_ms });
}
