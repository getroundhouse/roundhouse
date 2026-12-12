use std::collections::VecDeque;
use std::time::Duration;

use gpui_kit::FrameSample;

use super::usage::Usage;

pub(super) const SPAN: Duration = Duration::from_secs(5);
pub(super) const COLUMNS: u16 = 120;

/// A column covers about 42 ms. Keep the worst frame in it so a hitch stays visible on a fast display.
#[derive(Default)]
pub(super) struct Column {
    pub(super) worst: Option<FrameSample>,
    pub(super) scroll: bool,
}

pub(super) struct Plot {
    pub(super) columns: Vec<Column>,
    pub(super) budget: Duration,
    pub(super) fps: Option<f64>,
    pub(super) missed_percent: Option<f64>,
    pub(super) usage: Usage,
    pub(super) p99: Duration,
    pub(super) peak: Duration,
    pub(super) slowest: Option<usize>,
}

impl Plot {
    pub(super) fn new(frames: &VecDeque<FrameSample>, refresh: Option<Duration>, usage: Usage) -> Self {
        let budget = refresh.filter(|time| !time.is_zero()).unwrap_or(Duration::from_secs_f64(1.0 / 60.0));
        let mut plot = Self {
            columns: (0..COLUMNS).map(|_| Column::default()).collect(),
            budget,
            fps: None,
            missed_percent: None,
            usage,
            p99: Duration::ZERO,
            peak: Duration::ZERO,
            slowest: None,
        };
        let mut age = Duration::ZERO;
        let mut gaps = Vec::with_capacity(frames.len());
        let mut total = Duration::ZERO;
        let mut missed = 0;
        for frame in frames.iter().rev() {
            let ago = age.as_nanos() * u128::from(COLUMNS) / SPAN.as_nanos();
            let Ok(ago) = usize::try_from(ago) else { break };
            let Some(index) = (plot.columns.len() - 1).checked_sub(ago) else { break };
            let column = &mut plot.columns[index];
            column.scroll |= frame.scrolled;
            age += frame.interval.unwrap_or_default();
            let Some(gap) = interval(frame) else { continue };
            gaps.push(gap);
            total += gap;
            missed += u32::from(late(gap, budget));
            if column.worst.and_then(|f| f.interval).is_none_or(|previous| gap > previous) {
                column.worst = Some(*frame);
            }
            if gap > plot.peak {
                plot.peak = gap;
                plot.slowest = Some(index);
            }
        }
        if !gaps.is_empty() {
            let rank = (gaps.len() * 99).div_ceil(100) - 1;
            plot.p99 = *gaps.select_nth_unstable(rank).1;
            let count = f64::from(u32::try_from(gaps.len()).unwrap_or(u32::MAX));
            plot.fps = Some(count / total.as_secs_f64());
            plot.missed_percent = Some(100.0 * f64::from(missed) / count);
        }
        plot
    }

    /// Pick the closest filled column, including when a thin spike is a pixel away.
    pub(super) fn nearest(&self, fraction: f32) -> Option<usize> {
        let x = fraction * f32::from(COLUMNS);
        (0..COLUMNS)
            .filter(|&i| self.columns[usize::from(i)].worst.is_some())
            .min_by(|&a, &b| {
                let distance = |i| (f32::from(i) + 0.5 - x).abs();
                distance(a).total_cmp(&distance(b))
            })
            .map(usize::from)
    }
}

/// At least one refresh late, rounding to the nearest refresh to allow for jitter.
pub(super) fn late(gap: Duration, budget: Duration) -> bool {
    gap.div_duration_f64(budget) >= 1.5
}

pub(super) fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// Leave a gap between blinks of a caret. Keep long stalls when another frame was already due or the work itself
/// took that long.
fn interval(frame: &FrameSample) -> Option<Duration> {
    let gap = frame.interval.filter(|gap| !gap.is_zero())?;
    let work = (frame.main_wait.unwrap_or_default() + frame.draw + frame.submit).max(frame.input.unwrap_or_default());
    (frame.continuous || gap.saturating_sub(work) < Duration::from_millis(200)).then_some(gap)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gap(millis: u64) -> FrameSample {
        FrameSample { interval: Some(Duration::from_millis(millis)), ..FrameSample::default() }
    }

    #[test]
    fn pauses_between_blinks_leave_a_gap_but_stalls_during_animation_or_submission_count() {
        let blink = gap(500);
        let moving = FrameSample { continuous: true, ..blink };
        let blocked = FrameSample { submit: Duration::from_millis(470), ..blink };
        let queued = FrameSample { main_wait: Some(Duration::from_millis(480)), ..blink };
        assert_eq!(interval(&queued), queued.interval);
        assert_eq!(interval(&blink), None);
        assert_eq!(interval(&moving), moving.interval);
        assert_eq!(interval(&blocked), blocked.interval);
        assert_eq!(interval(&gap(55)), Some(Duration::from_millis(55)));
    }

    #[test]
    fn the_rate_counts_active_time_and_a_single_hitch_shows_up_in_the_maximum() {
        let mut frames = VecDeque::from([gap(10); 99]);
        frames.push_back(gap(60));
        frames.push_back(gap(500));
        let plot = Plot::new(&frames, None, Usage::default());
        assert_eq!(plot.missed_percent, Some(1.0));
        assert_eq!(plot.p99, Duration::from_millis(10));
        assert_eq!(plot.peak, Duration::from_millis(60));
        assert_eq!(format!("{:.0}", plot.fps.unwrap()), "95");
    }

    #[test]
    fn missed_counts_every_late_interval_even_in_one_column_and_ignores_idle_time() {
        let mut frames = VecDeque::from([gap(500)]);
        let plot = |frames: &VecDeque<_>| Plot::new(frames, Some(Duration::from_millis(10)), Usage::default());
        assert_eq!(plot(&frames).missed_percent, None);
        frames.extend([gap(14), gap(15), gap(16), gap(10)]);
        assert_eq!(plot(&frames).missed_percent, Some(50.0));
        assert_eq!(Plot::new(&frames, None, Usage::default()).missed_percent, Some(0.0));
    }

    #[test]
    fn choosing_a_column_reads_all_the_times_from_its_slowest_frame() {
        let fast = FrameSample { scrolled: true, draw: Duration::from_millis(6), ..gap(8) };
        let slow = FrameSample { submit: Duration::from_millis(27), ..gap(33) };
        let plot = Plot::new(&VecDeque::from([gap(55), gap(5000), slow, fast]), None, Usage::default());
        let selected = plot.nearest(1.0).unwrap();
        assert_eq!(plot.slowest, Some(selected));
        let column = &plot.columns[selected];
        let frame = column.worst.unwrap();
        assert!(column.scroll);
        assert!(!frame.scrolled);
        assert_eq!(frame.draw, Duration::ZERO);
        assert_eq!(frame.submit, slow.submit);
        assert_eq!(plot.peak, Duration::from_millis(33));
    }
}
