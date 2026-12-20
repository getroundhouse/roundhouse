use std::time::{Duration, Instant};

/// Encoded OTLP bytes before the transport envelope.
pub const MAX_BATCH_BYTES: usize = 64 * 1024;
const BYTES_PER_SECOND: u64 = 16 * 1024;

/// Producer and receiver each allow a burst of four seconds of traffic.
pub struct BatchRate {
    bytes_per_second: u64,
    paid_through: Option<Instant>,
}

impl Default for BatchRate {
    fn default() -> Self {
        Self { bytes_per_second: BYTES_PER_SECOND, paid_through: None }
    }
}

impl BatchRate {
    pub fn logs() -> Self {
        Self { bytes_per_second: 2 * BYTES_PER_SECOND, paid_through: None }
    }

    /// Charge a batch or return how long to wait before trying again. The
    /// producer may have evicted this batch by then, so waiting costs nothing.
    pub fn try_take(&mut self, now: Instant, bytes: usize) -> Result<(), Duration> {
        let bytes = u64::try_from(bytes.min(MAX_BATCH_BYTES)).unwrap_or_default();
        let cost = Duration::from_nanos((bytes * 1_000_000_000).div_ceil(self.bytes_per_second));
        let end = self.paid_through.unwrap_or(now).max(now) + cost;
        let wait = end.saturating_duration_since(now + Duration::from_secs(4));
        if !wait.is_zero() {
            return Err(wait);
        }
        self.paid_through = Some(end);
        Ok(())
    }
}

#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum Receipt {
    /// The batch is durable, including when an earlier reply was lost.
    #[n(1)]
    Committed,
    /// Keep the batch while the link or store is unavailable.
    #[n(2)]
    Retry,
    /// Invalid data cannot become usable on a retry.
    #[n(3)]
    Rejected,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_can_send_twice_as_many_bytes() {
        let now = Instant::now();
        let mut rate = BatchRate::logs();
        assert_eq!(rate.try_take(now, MAX_BATCH_BYTES), Ok(()));
        assert_eq!(rate.try_take(now, MAX_BATCH_BYTES), Ok(()));
        assert_eq!(rate.try_take(now, 32 * 1024), Err(Duration::from_secs(1)));
    }

    #[test]
    fn a_burst_spends_four_seconds_of_credit() {
        let now = Instant::now();
        let mut rate = BatchRate::default();
        assert_eq!(rate.try_take(now, MAX_BATCH_BYTES), Ok(()));
        assert_eq!(rate.try_take(now, 16 * 1024), Err(Duration::from_secs(1)));
        assert_eq!(rate.try_take(now + Duration::from_secs(1), 16 * 1024), Ok(()));
        assert_eq!(rate.try_take(now + Duration::from_secs(2), 16 * 1024), Ok(()));
        assert_eq!(rate.try_take(now + Duration::from_secs(30), MAX_BATCH_BYTES), Ok(()));
    }
}
