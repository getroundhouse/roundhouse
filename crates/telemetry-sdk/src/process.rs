use std::sync::{Arc, OnceLock};
use std::time::Duration;

use opentelemetry::KeyValue;
use opentelemetry::metrics::Meter;
use parking_lot::Mutex;

pub(crate) const SCOPE: &str = "roundhouse.process";
pub(crate) const MEMORY: &str = "process.memory.usage";
pub(crate) const CPU: &str = "process.cpu.time";
pub(crate) const MODE: &str = "cpu.mode";
pub(crate) const PID: &str = "process.pid";
pub(crate) const ROLE: &str = "roundhouse.process.role";
pub(crate) const RUN: &str = "roundhouse.run.id";
pub(crate) const CLI: &str = "roundhouse.cli.number";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProcessRole {
    Hub,
    Worker,
    /// A run is unique on the hub but can use several CLIs in succession.
    Agent {
        run: u64,
        cli: u32,
    },
}

impl ProcessRole {
    pub(crate) fn attributes(self, pid: u32) -> Option<Vec<KeyValue>> {
        let mut attributes = vec![KeyValue::new(PID, i64::from(pid))];
        let role = match self {
            Self::Hub => "hub",
            Self::Worker => "worker",
            Self::Agent { run, cli } => {
                attributes.push(KeyValue::new(RUN, i64::try_from(run).ok()?));
                attributes.push(KeyValue::new(CLI, i64::from(cli)));
                "agent"
            }
        };
        attributes.push(KeyValue::new(ROLE, role));
        Some(attributes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessSample {
    pub role: ProcessRole,
    pub pid: u32,
    pub resident_bytes: Option<u64>,
    /// Cumulative user and system time, in that order, excluding child processes.
    pub cpu: Option<(Duration, Duration)>,
}

impl ProcessSample {
    /// Register once for the process lifetime, including while a worker reconnects.
    /// Without a configured reader the SDK leaves the callbacks idle.
    pub fn observe(read: impl Fn() -> Vec<Self> + Send + Sync + 'static) {
        Self::register(&opentelemetry::global::meter(SCOPE), read);
    }

    pub(crate) fn register(meter: &Meter, read: impl Fn() -> Vec<Self> + Send + Sync + 'static) {
        let collection = Arc::new(Collection { read: OnceLock::new(), pending: Mutex::new(None) });
        let memory = collection.clone();
        meter
            .i64_observable_up_down_counter(MEMORY)
            .with_unit("By")
            .with_callback(move |observer| {
                for sample in memory.samples(MEMORY).iter() {
                    let Some(bytes) = sample.resident_bytes.and_then(|n| i64::try_from(n).ok()) else { continue };
                    let Some(attributes) = sample.role.attributes(sample.pid) else { continue };
                    observer.observe(bytes, &attributes);
                }
            })
            .build();
        let cpu = collection.clone();
        meter
            .f64_observable_counter(CPU)
            .with_unit("s")
            .with_callback(move |observer| {
                for sample in cpu.samples(CPU).iter() {
                    let Some((user, system)) = sample.cpu else { continue };
                    let Some(mut attributes) = sample.role.attributes(sample.pid) else { continue };
                    for (mode, time) in [("user", user), ("system", system)] {
                        attributes.push(KeyValue::new(MODE, mode));
                        observer.observe(time.as_secs_f64(), &attributes);
                        attributes.pop();
                    }
                }
            })
            .build();
        // A collection during registration can see just the first instrument.
        let _ = collection.read.set(read);
    }
}

struct Collection<F> {
    read: OnceLock<F>,
    pending: Mutex<Option<Snapshot>>,
}

struct Snapshot {
    instrument: &'static str,
    samples: Arc<[ProcessSample]>,
}

impl<F: Fn() -> Vec<ProcessSample>> Collection<F> {
    // The periodic reader calls each registered instrument once per collection, in either order.
    // Only the other instrument can consume the snapshot, and only once.
    fn samples(&self, instrument: &'static str) -> Arc<[ProcessSample]> {
        let Some(read) = self.read.get() else { return Arc::default() };
        if let Some(snapshot) = self.pending.lock().take()
            && snapshot.instrument != instrument
        {
            return snapshot.samples;
        }
        let samples: Arc<[_]> = read().into();
        *self.pending.lock() = Some(Snapshot { instrument, samples: samples.clone() });
        samples
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[test]
    fn either_instrument_can_read_first_and_a_repeated_callback_discards_the_unpaired_snapshot() {
        let pid = AtomicU32::new(0);
        let read = || {
            vec![ProcessSample {
                role: ProcessRole::Worker,
                pid: pid.fetch_add(1, Ordering::Relaxed) + 1,
                resident_bytes: Some(0),
                cpu: Some((Duration::ZERO, Duration::ZERO)),
            }]
        };
        let collection = Collection { read: OnceLock::new(), pending: Mutex::new(None) };
        assert!(collection.samples(MEMORY).is_empty());
        assert!(collection.read.set(read).is_ok());

        let observed = [CPU, MEMORY, MEMORY, CPU, CPU, CPU, MEMORY, MEMORY, MEMORY, CPU]
            .map(|instrument| collection.samples(instrument)[0].pid);

        assert_eq!(observed, [1, 1, 2, 2, 3, 4, 4, 5, 6, 6]);
    }
}
