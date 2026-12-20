use opentelemetry::KeyValue;
use opentelemetry::metrics::Meter;

pub(crate) const SCOPE: &str = "roundhouse.agent";
pub(crate) const MEMORY: &str = "process.memory.usage";
pub(crate) const PID: &str = "process.pid";
pub(crate) const RUN: &str = "roundhouse.run.id";
pub(crate) const CLI: &str = "roundhouse.cli.number";

/// A worker measures only the CLI it started. The hub can look up the chat from
/// the run, which is unique on that hub. A run can use several CLIs in succession.
pub struct AgentMemory {
    pub run: u64,
    pub cli: u32,
    pub pid: u32,
    pub resident_bytes: u64,
}

impl AgentMemory {
    /// Register once for the worker's lifetime, including while it reconnects.
    /// Without a configured reader the SDK leaves the callback idle.
    pub fn observe(read: impl Fn() -> Vec<Self> + Send + Sync + 'static) {
        Self::register(&opentelemetry::global::meter(SCOPE), read);
    }

    pub(crate) fn register(meter: &Meter, read: impl Fn() -> Vec<Self> + Send + Sync + 'static) {
        // One callback serves every CLI. The exporter moves the identity into
        // the OTLP resource so each agent's memory has the same metric labels.
        meter
            .i64_observable_up_down_counter(MEMORY)
            .with_unit("By")
            .with_callback(move |memory| {
                for sample in read() {
                    let (Ok(bytes), Ok(run)) = (i64::try_from(sample.resident_bytes), i64::try_from(sample.run)) else {
                        continue;
                    };
                    memory.observe(
                        bytes,
                        &[
                            KeyValue::new(PID, i64::from(sample.pid)),
                            KeyValue::new(RUN, run),
                            KeyValue::new(CLI, i64::from(sample.cli)),
                        ],
                    );
                }
            })
            .build();
    }
}
