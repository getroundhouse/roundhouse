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
    /// A single sender reserves the next batch before sending. Include replays.
    pub fn reserve(&mut self, now: Instant, bytes: usize) -> Duration {
        let bytes = u64::try_from(bytes.min(MAX_METRIC_BYTES)).unwrap_or_default();
        let cost = Duration::from_nanos((bytes * 1_000_000_000).div_ceil(BYTES_PER_SECOND));
        let end = self.paid_through.unwrap_or(now).max(now) + cost;
        self.paid_through = Some(end);
        end.saturating_duration_since(now).saturating_sub(Duration::from_secs(4))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_spends_four_seconds_of_credit() {
        let now = Instant::now();
        let mut rate = MetricRate::default();
        assert_eq!(rate.reserve(now, MAX_METRIC_BYTES), Duration::ZERO);
        assert_eq!(rate.reserve(now, 16 * 1024), Duration::from_secs(1));
        assert_eq!(rate.reserve(now + Duration::from_secs(2), 16 * 1024), Duration::ZERO);
        assert_eq!(rate.reserve(now + Duration::from_secs(30), MAX_METRIC_BYTES), Duration::ZERO);
    }
}
