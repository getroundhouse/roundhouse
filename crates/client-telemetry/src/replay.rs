use std::time::{Duration, Instant};

use client_core::{Hub, Round, Scheduled};
use protocol::client::telemetry::{KEEP_MS, Receipt, Signal, TelemetryClient};
use protocol::model::HubKey;
use protocol::telemetry::BatchRate;
use rusqlite::Result;

use super::delivery::{Message, now_ms};
use super::queue::Queue;

// Give a busy receiver time to admit other work. A reconnect wakes the sender sooner.
const RETRY: Duration = Duration::from_secs(1);

pub(super) struct Replay {
    queue: Queue,
    peers: Vec<Peer>,
    rates: [(Signal, BatchRate); 3],
}

struct Peer {
    key: HubKey,
    hub: Hub,
    rounds: flume::Receiver<()>,
    round: Round,
    pending: Option<Pending>,
    stalled: bool,
    unsupported: bool,
    retry: Option<Instant>,
    first_signal: usize,
}

struct Pending {
    id: i64,
    receipt: flume::Receiver<rrpc::Result<Receipt>>,
    _running: Scheduled,
}

enum Event {
    Input(Message),
    Stop,
    Wake,
    Reconnected(usize),
    Answer(usize, rrpc::Result<Receipt>),
}

impl Replay {
    pub(super) fn run(queue: Queue, input: &flume::Receiver<Message>) -> Result<()> {
        let mut replay = Self {
            queue,
            peers: Vec::new(),
            rates: [Signal::Logs, Signal::Metrics, Signal::Traces].map(|signal| (signal, signal.rate())),
        };
        loop {
            // Apply queued pairing changes before choosing another destination.
            for message in input.try_iter().take(input.len()) {
                replay.handle(message)?;
            }
            let now = now_ms();
            let expiry = replay.queue.expire(now)?;
            let mut wake = expiry.map(|at| Duration::from_millis(u64::try_from(at - now).unwrap_or_default()));
            if expiry.is_some() {
                replay.send(now, &mut wake)?;
            }
            match replay.wait(input, wake) {
                Event::Stop => return Ok(()),
                Event::Wake => (),
                Event::Input(message) => replay.handle(message)?,
                Event::Reconnected(index) => {
                    let peer = &mut replay.peers[index];
                    // We may already have sent on this round before its notification arrived.
                    if peer.round != peer.hub.round() {
                        peer.unsupported = false;
                        peer.retry = None;
                        peer.pending = None;
                    }
                }
                Event::Answer(index, answer) => {
                    let peer = &mut replay.peers[index];
                    if let Some(request) = peer.pending.take() {
                        peer.finish(&replay.queue, request.id, answer)?;
                    }
                }
            }
        }
    }

    fn handle(&mut self, message: Message) -> Result<()> {
        match message {
            Message::Save(targets, signal, bytes, at) => self.queue.save(&targets, signal, &bytes, at)?,
            Message::Paired(keys) => {
                self.peers.retain(|peer| keys.contains(&peer.key));
                self.queue.retain(&keys)?;
            }
            Message::Attach(key, hub) => {
                self.peers.retain(|peer| peer.key != key);
                self.peers.push(Peer {
                    key,
                    rounds: hub.rounds(),
                    round: hub.round(),
                    hub,
                    pending: None,
                    stalled: false,
                    unsupported: false,
                    retry: None,
                    first_signal: 0,
                });
            }
            Message::Flush(done) => {
                let _ = done.try_send(());
            }
        }
        Ok(())
    }

    fn wait(&self, input: &flume::Receiver<Message>, wake: Option<Duration>) -> Event {
        let mut select = flume::Selector::new().recv(input, |message| message.map_or(Event::Stop, Event::Input));
        for (index, peer) in self.peers.iter().enumerate() {
            select = select.recv(&peer.rounds, move |_| Event::Reconnected(index));
            if let Some(pending) = &peer.pending {
                select = select.recv(&pending.receipt, move |answer| {
                    Event::Answer(index, answer.unwrap_or(Err(rrpc::Error::Disconnected)))
                });
            }
        }
        match wake {
            Some(delay) => select.wait_timeout(delay).unwrap_or(Event::Wake),
            None => select.wait(),
        }
    }

    fn send(&mut self, now: i64, wake: &mut Option<Duration>) -> Result<()> {
        let mut last = None;
        for (index, peer) in self.peers.iter_mut().enumerate() {
            if peer.pending.is_some() || peer.unsupported {
                continue;
            }
            if let Some(delay) = peer.retry.and_then(|until| until.checked_duration_since(Instant::now())) {
                sooner(wake, delay);
                continue;
            }
            let (round, Some(connection)) = peer.hub.connection_round() else { continue };
            peer.round = round;
            for offset in 0..self.rates.len() {
                let slot = (peer.first_signal + offset) % self.rates.len();
                let (signal, rate) = &mut self.rates[slot];
                let Some(next) = self.queue.next(&peer.key, *signal, now)? else { continue };
                if next.batch.age_ms >= KEEP_MS.unsigned_abs() {
                    sooner(wake, Duration::ZERO);
                    continue;
                }
                if let Err(delay) = rate.try_take(Instant::now(), next.batch.otlp.len()) {
                    sooner(wake, delay);
                    continue;
                }
                match connection.schedule_call(&peer.key, |client| TelemetryClient::new(client).submit(next.batch)) {
                    Ok((task, receipt)) => peer.pending = Some(Pending { id: next.id, receipt, _running: task }),
                    Err(error) => {
                        peer.failed(Some(error));
                        if !peer.unsupported {
                            sooner(wake, RETRY);
                        }
                    }
                }
                peer.first_signal = (slot + 1) % self.rates.len();
                last = Some(index);
                break;
            }
        }
        // Give the next hub first use of the producer's shared byte allowance.
        if let Some(index) = last {
            self.peers.rotate_left(index + 1);
        }
        Ok(())
    }
}

fn sooner(wake: &mut Option<Duration>, delay: Duration) {
    *wake = Some(wake.map_or(delay, |old| old.min(delay)));
}

impl Peer {
    fn finish(&mut self, queue: &Queue, id: i64, answer: rrpc::Result<Receipt>) -> Result<()> {
        match answer {
            Err(error) => self.failed(Some(error)),
            Ok(Receipt::Retry) => self.failed(None),
            Ok(receipt) => {
                if receipt == Receipt::Rejected {
                    tracing::warn!(name: "telemetry.rejected", id, "Hub rejected a telemetry batch");
                } else if self.stalled {
                    tracing::info!(name: "telemetry.resumed", id, "Hub acknowledged telemetry again");
                    self.stalled = false;
                }
                self.retry = None;
                queue.acknowledge(&self.key, id, &receipt)?;
            }
        }
        Ok(())
    }

    fn failed(&mut self, error: Option<rrpc::Error>) {
        if !self.stalled {
            tracing::warn!(name: "telemetry.stalled", ?error, "Telemetry delivery paused");
            self.stalled = true;
        }
        self.unsupported =
            matches!(error, Some(rrpc::Error::Unsupported | rrpc::Error::Unauthorized | rrpc::Error::Incompatible));
        self.retry = Some(Instant::now() + RETRY);
    }
}
