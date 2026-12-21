use std::time::Instant;

/// Bluetooth voice rates include 8, 16 and 24 kHz. Music commonly returns at 44.1 or 48 kHz.
pub(super) fn voice(hz: Option<f64>) -> bool {
    hz.is_some_and(|rate| rate > 0.0 && rate < 44_100.0)
}

enum Wake<T> {
    Job(T),
    Changed,
}

/// Another hold or a request to finish quitting interrupts the wait for a better rate.
pub(super) fn wait<T>(
    jobs: &flume::Receiver<T>,
    changed: &flume::Receiver<()>,
    mut current: impl FnMut() -> Option<f64>,
    until: Instant,
) -> Option<T> {
    // Check after subscribing in case the output changed while the listeners were being installed.
    while voice(current()) && Instant::now() < until {
        let wake = flume::Selector::new()
            .recv(jobs, |job| job.map(Wake::Job))
            .recv(changed, |event| event.map(|()| Wake::Changed))
            .wait_deadline(until);
        match wake {
            Ok(Ok(Wake::Changed)) => {}
            Ok(Ok(Wake::Job(job))) => return Some(job),
            Ok(Err(_)) | Err(_) => break,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::wait;

    #[test]
    fn playback_waits_through_voice_rates_until_music_returns_or_the_output_changes() {
        for last in [Some(44_100.0), Some(48_000.0), None] {
            let (_send, jobs) = flume::unbounded::<()>();
            let (notify, changed) = flume::unbounded();
            let mut rates = [Some(16_000.0), Some(24_000.0), last].into_iter();
            notify.send(()).unwrap();
            notify.send(()).unwrap();
            drop(notify);

            assert_eq!(wait(&jobs, &changed, || rates.next().unwrap(), Instant::now() + waiting::LIMIT), None);
            assert_eq!(rates.len(), 0);
        }
    }

    #[test]
    fn only_a_voice_rate_with_time_left_waits_for_a_change_or_another_job() {
        for (hz, limit, takes_job) in [
            (8_000.0, waiting::LIMIT, true),
            (24_000.0, waiting::LIMIT, true),
            (24_000.0, Duration::ZERO, false),
            (44_100.0, waiting::LIMIT, false),
            (48_000.0, waiting::LIMIT, false),
            (0.0, waiting::LIMIT, false),
        ] {
            let (send, jobs) = flume::unbounded();
            let (_notify, changed) = flume::bounded(1);
            send.send(42).unwrap();

            let job = wait(&jobs, &changed, || Some(hz), Instant::now() + limit);

            assert_eq!(job, takes_job.then_some(42), "{hz} Hz, {limit:?}");
            assert_eq!(jobs.is_empty(), takes_job);
        }
    }
}
