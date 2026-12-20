use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use client_core::diagnostics::{Completed, ConnectionReading, IpVersion, Path, Pending};

use super::connection::Change;
use super::history::{COLUMNS, Plot, SPAN};
use super::route;

#[derive(Clone, Default)]
pub(crate) struct Reading {
    pub(crate) round: Option<u64>,
    pub(crate) connected: bool,
    pub(crate) reconnects: u64,
    pub(crate) path: Option<Path>,
    pub(crate) direct: Option<IpVersion>,
    pub(crate) relay: Option<Arc<str>>,
    pub(crate) rtt: Option<Duration>,
    pub(crate) down: Option<f32>,
    pub(crate) up: Option<f32>,
    pub(crate) pending: Pending,
}

#[derive(Clone)]
pub(super) struct Sample {
    pub(super) at: Instant,
    pub(super) connection: ConnectionReading,
    pub(super) pending: Pending,
}

impl Sample {
    fn reading(&self, first_round: u64) -> Reading {
        let mut reading = Reading {
            round: Some(self.connection.round),
            connected: self.connection.connected,
            reconnects: self.connection.round.saturating_sub(first_round),
            pending: self.pending,
            ..Reading::default()
        };
        if let Some(net) = &self.connection.network {
            reading.relay.clone_from(&net.relay);
            reading.path = net.path;
            reading.direct = net.direct;
            reading.rtt = net.rtt;
        }
        reading
    }
}

#[derive(Default)]
pub(super) struct History {
    samples: VecDeque<(Instant, Sample)>,
    first_round: Option<u64>,
    changes: VecDeque<(Instant, &'static str)>,
}

pub(crate) struct Snapshot {
    pub(crate) frames: Plot,
    pub(crate) readings: Vec<Option<Reading>>,
    pub(crate) changes: Vec<Change>,
    pub(crate) variation: Option<Duration>,
    pub(crate) loss: Option<f64>,
    pub(crate) requests: Vec<Option<Completed>>,
    pub(crate) p95: Option<Duration>,
    pub(crate) slowest: Option<Completed>,
    pub(crate) count: usize,
    pub(crate) retries: usize,
    pub(crate) timeouts: usize,
}

pub(super) fn column(age: Duration) -> Option<usize> {
    let ago = age.as_nanos() * u128::from(COLUMNS) / SPAN.as_nanos();
    let age = usize::try_from(ago).ok()?;
    (usize::from(COLUMNS) - 1).checked_sub(age)
}

impl History {
    /// Returns the next sampling deadline and whether the connection display changed.
    /// Keep the column boundaries fixed from the first sample so a late
    /// reading can't open a gap that moves on every redraw. Rates still use the actual time of each read.
    pub(super) fn push(&mut self, sample: Sample) -> (Instant, bool) {
        let period = SPAN / u32::from(COLUMNS);
        let last = self.samples.back().map_or(sample.at, |(start, _)| *start);
        let late = sample.at.duration_since(last).as_nanos() % period.as_nanos();
        let offset = Duration::from_nanos(u64::try_from(late).unwrap_or_default());
        let start = sample.at.checked_sub(offset).unwrap_or(last);
        self.first_round.get_or_insert(sample.connection.round.max(1));
        // Keep the preceding counter reading for the first visible interval.
        while self.samples.get(1).is_some_and(|(at, _)| start.duration_since(*at) >= SPAN) {
            self.samples.pop_front();
        }
        let changed = self.record_changes(start, &sample.connection);
        self.samples.push_back((start, sample));
        (start + period, changed)
    }

    fn record_changes(&mut self, start: Instant, connection: &ConnectionReading) -> bool {
        let mut redraw = false;
        while self.changes.front().is_some_and(|(at, _)| start.duration_since(*at) >= SPAN) {
            self.changes.pop_front();
            redraw = true;
        }
        if let Some((_, last)) = self.samples.back()
            && route::paths_changed(&last.connection, connection)
        {
            if let Some(event) = route::event(&last.connection, connection) {
                self.changes.push_back((start, event));
            }
            redraw = true;
        }
        redraw
    }

    pub(super) fn snapshot(&self, frames: Plot, calls: &[Completed], now: Instant) -> Snapshot {
        let mut readings = vec![None; usize::from(COLUMNS)];
        let changes = self
            .changes
            .iter()
            .map(|&(at, event)| (now.duration_since(at), event))
            .filter(|(age, _)| *age < SPAN)
            .collect();
        let mut variation = Duration::ZERO;
        let mut pairs = 0_u32;
        let (mut lost, mut sent) = (0_u64, 0_u64);
        let mut previous: Option<&Sample> = None;
        for (start, sample) in &self.samples {
            let before = previous.replace(sample);
            let age = now.duration_since(*start);
            let Some(i) = column(age) else { continue };
            let mut reading = sample.reading(self.first_round.unwrap_or(0));
            if let Some(net) = &sample.connection.network {
                // A reconnect starts new counters. A path switch keeps counters but starts a new RTT series.
                if let Some(last) = before.filter(|s| s.connection.round == sample.connection.round)
                    && let Some(old) = &last.connection.network
                    && let Some(elapsed) =
                        sample.at.checked_duration_since(last.at).filter(|d| !d.is_zero() && *d <= SPAN)
                {
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "The graph shows three significant digits of a counter delta."
                    )]
                    let rate = |n: u64| n as f32 / elapsed.as_secs_f32();
                    reading.down = net.received.checked_sub(old.received).map(rate);
                    reading.up = net.sent.checked_sub(old.sent).map(rate);
                    lost += net.lost.saturating_sub(old.lost);
                    sent += net.packets.saturating_sub(old.packets);
                    if route::same_route(old, net)
                        && let Some((a, b)) = net.rtt.zip(old.rtt)
                    {
                        variation += a.abs_diff(b);
                        pairs += 1;
                    }
                }
            }
            readings[i] = Some(reading);
        }
        #[expect(clippy::cast_precision_loss, reason = "Only tenths of a percent are displayed.")]
        let percent = if sent > 0 { Some(100.0 * lost as f64 / sent as f64) } else { None };
        let mut result = Snapshot {
            frames,
            readings,
            changes,
            variation: variation.checked_div(pairs),
            loss: percent,
            requests: vec![None; usize::from(COLUMNS)],
            p95: None,
            slowest: None,
            count: 0,
            retries: 0,
            timeouts: 0,
        };
        result.add_calls(calls, now);
        result
    }
}

impl Snapshot {
    fn add_calls(&mut self, calls: &[Completed], now: Instant) {
        let mut times = Vec::with_capacity(calls.len());
        for &call in calls {
            let Some(index) = column(now.duration_since(call.end)) else { continue };
            times.push(call.elapsed);
            self.retries += usize::from(call.retry);
            self.timeouts += usize::from(call.timeout);
            if self.requests[index].is_none_or(|s| s.elapsed < call.elapsed) {
                self.requests[index] = Some(call);
            }
            if self.slowest.is_none_or(|s| s.elapsed < call.elapsed) {
                self.slowest = Some(call);
            }
        }
        self.count = times.len();
        if !times.is_empty() {
            let rank = (times.len() * 95).div_ceil(100) - 1;
            self.p95 = Some(*times.select_nth_unstable(rank).1);
        }
    }

    pub(super) fn reading(&self, selected: Option<usize>) -> Reading {
        let end = selected.unwrap_or(self.readings.len() - 1);
        self.readings[..=end].iter().rev().flatten().next().cloned().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use client_core::diagnostics::Network;

    use super::*;
    use crate::performance::usage::Usage;

    fn frames() -> Plot {
        Plot::new(&VecDeque::new(), None, Usage::default(), Duration::ZERO)
    }

    #[test]
    fn late_samples_leave_no_moving_gaps_between_network_readings_as_the_window_redraws() {
        let mut history = History::default();
        let start = Instant::now();
        let ms = Duration::from_millis;
        let mut network = Network { path: Some(Path::Direct(IpVersion::V4)), rtt: Some(ms(25)), ..Network::default() };
        for i in 0..=49 {
            let at = start + ms(i * 101);
            network.received = i * 101;
            let (next, redraw) = history.push(Sample {
                at,
                connection: ConnectionReading { round: 1, connected: true, network: Some(network.clone()) },
                pending: Pending::default(),
            });
            assert!(!redraw);
            assert_eq!(next, start + ms((i + 1) * 100));
        }

        for offset in 0..100 {
            let plot = history.snapshot(frames(), &[], start + ms(49 * 101 + offset));
            for (i, reading) in plot.readings[1..49].iter().enumerate() {
                let reading = reading.as_ref().unwrap_or_else(|| panic!("gap at column {} after {offset} ms", i + 1));
                assert_eq!(reading.rtt, network.rtt);
                assert_eq!(reading.down.map(f32::round), Some(1000.0));
            }
        }
    }

    #[test]
    fn rates_use_the_time_between_reads_and_never_bridge_a_reconnect() {
        let mut history = History::default();
        let start = Instant::now();
        let ms = Duration::from_millis;
        let mut net = Network {
            path: Some(Path::Direct(IpVersion::V4)),
            relay: Some("first.example".into()),
            rtt: Some(ms(25)),
            received: 600,
            sent: 200,
            packets: 50,
            lost: 3,
            ..Network::default()
        };
        let mut sample = Sample {
            at: start,
            connection: ConnectionReading { round: 2, connected: true, network: Some(net.clone()) },
            pending: Pending::default(),
        };
        history.push(sample.clone());
        net.received += 1200;
        net.sent += 300;
        net.packets += 100;
        net.lost += 2;
        net.rtt = Some(ms(31));
        sample.connection.network = Some(net);
        sample.at += ms(250);
        let (deadline, _) = history.push(sample.clone());
        assert_eq!(deadline, start + ms(300));
        let plot = history.snapshot(frames(), &[], sample.at);
        assert!(plot.readings[48].is_none());
        let reading = plot.reading(None);
        assert_eq!((reading.down, reading.up), (Some(4800.0), Some(1200.0)));
        assert_eq!(plot.loss, Some(2.0));
        assert_eq!(plot.variation, Some(ms(6)));
        assert_eq!(plot.reading(None).reconnects, 0);

        sample.at += ms(100);
        sample.connection.connected = false;
        sample.connection.network = None;
        history.push(sample.clone());
        sample.at += ms(100);
        sample.connection.round += 1;
        sample.connection.connected = true;
        sample.connection.network = Some(Network {
            path: Some(Path::Relay),
            relay: Some("second.example".into()),
            rtt: Some(ms(90)),
            ..Network::default()
        });
        history.push(sample.clone());
        let plot = history.snapshot(frames(), &[], sample.at);
        assert_eq!(plot.reading(None).reconnects, 1);
        assert_eq!(plot.reading(None).relay.as_deref(), Some("second.example"));
        assert_eq!(plot.reading(Some(48)).relay, None);
        assert_eq!(plot.reading(Some(47)).relay.as_deref(), Some("first.example"));
        assert_eq!(plot.reading(None).down, None);
        assert_eq!(plot.reading(Some(48)).path, None);
        assert_eq!(plot.reading(Some(48)).rtt, None);
        assert_eq!(plot.reading(Some(47)).rtt, Some(ms(31)));
        assert_eq!(plot.variation, Some(ms(6)));
        assert_eq!(history.snapshot(frames(), &[], sample.at + SPAN).reading(None).path, None);
    }

    #[test]
    fn switching_relays_starts_a_new_latency_series_on_the_same_connection() {
        let mut history = History::default();
        let at = Instant::now();
        let ms = Duration::from_millis;
        for (offset, host, latency) in [(0, "one.example", 25), (100, "two.example", 80), (200, "two.example", 84)] {
            let network = Network {
                path: Some(Path::Relay),
                relay: Some(host.into()),
                rtt: Some(ms(latency)),
                ..Network::default()
            };
            let connection = ConnectionReading { round: 1, connected: true, network: Some(network) };
            history.push(Sample { at: at + ms(offset), connection, pending: Pending::default() });
        }
        let plot = history.snapshot(frames(), &[], at + ms(200));
        assert_eq!(plot.changes, [(ms(100), "Switched relays")]);
        assert_eq!(plot.variation, Some(ms(4)));
        assert_eq!(plot.reading(None).reconnects, 0);
        assert_eq!(plot.reading(Some(47)).relay.as_deref(), Some("one.example"));
        assert_eq!(plot.reading(None).relay.as_deref(), Some("two.example"));
    }

    #[test]
    fn request_percentiles_use_every_completion_even_when_one_bar_covers_them_all() {
        let start = Instant::now();
        let now = start + SPAN;
        let calls: Vec<_> = (1..=21)
            .map(|n| Completed {
                name: "List",
                elapsed: Duration::from_millis(n),
                end: if n == 21 { start } else { now },
                queued: None,
                first_byte: None,
                download: None,
                decode: None,
                retry: n == 2,
                timeout: n == 1,
            })
            .collect();
        let plot = History::default().snapshot(frames(), &calls, now);
        assert_eq!(plot.p95, Some(Duration::from_millis(19)));
        assert_eq!((plot.count, plot.retries, plot.timeouts), (20, 1, 1));
        assert_eq!(plot.requests.iter().flatten().count(), 1);
        assert_eq!(plot.requests[49].unwrap().elapsed, Duration::from_millis(20));
    }
}
