use std::time::{Duration, Instant};

/// Encoded OTLP bytes, before the transport envelope. Each producer and its
/// receiver independently allow four seconds of traffic in a single burst.
pub const MAX_METRIC_BYTES: usize = 64 * 1024;
const BYTES_PER_SECOND: u64 = 16 * 1024;

#[derive(Default)]
pub struct MetricRate {
    paid_through: Option<Instant>,
}

impl MetricRate {
    /// Charge a batch or return how long to wait before trying again. The
    /// producer may have evicted this batch by then, so waiting costs nothing.
    pub fn try_take(&mut self, now: Instant, bytes: usize) -> Result<(), Duration> {
        let bytes = u64::try_from(bytes.min(MAX_METRIC_BYTES)).unwrap_or_default();
        let cost = Duration::from_nanos((bytes * 1_000_000_000).div_ceil(BYTES_PER_SECOND));
        let end = self.paid_through.unwrap_or(now).max(now) + cost;
        let wait = end.saturating_duration_since(now + Duration::from_secs(4));
        if !wait.is_zero() {
            return Err(wait);
        }
        self.paid_through = Some(end);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_spends_four_seconds_of_credit() {
        let now = Instant::now();
        let mut rate = MetricRate::default();
        assert_eq!(rate.try_take(now, MAX_METRIC_BYTES), Ok(()));
        assert_eq!(rate.try_take(now, 16 * 1024), Err(Duration::from_secs(1)));
        assert_eq!(rate.try_take(now + Duration::from_secs(1), 16 * 1024), Ok(()));
        assert_eq!(rate.try_take(now + Duration::from_secs(2), 16 * 1024), Ok(()));
        assert_eq!(rate.try_take(now + Duration::from_secs(30), MAX_METRIC_BYTES), Ok(()));
    }
}
