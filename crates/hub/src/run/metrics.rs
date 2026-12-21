//! Connect the daemon's periodic exporter to the store once the hub has opened it.

use std::sync::{Arc, OnceLock, Weak};

use process::ProcessRecord;
use telemetry_sdk::{ProcessRole, ProcessSample};

use crate::hub::Hub;

#[derive(Clone, Default)]
pub struct ProcessMetrics(Arc<OnceLock<Weak<Hub>>>);

impl ProcessMetrics {
    pub fn submit(&self, bytes: &[u8]) {
        if let Some(hub) = self.0.get().and_then(Weak::upgrade) {
            hub.telemetry.record_hub(bytes, hub.now_ms());
        }
    }

    pub(super) fn observe(self, hub: &Arc<Hub>) {
        let _ = self.0.set(Arc::downgrade(hub));
        let record = ProcessRecord::capture(std::process::id());
        ProcessSample::observe(move || {
            let Some(usage) = record.usage() else { return Vec::new() };
            vec![ProcessSample {
                role: ProcessRole::Hub,
                pid: record.pid,
                resident_bytes: usage.resident_bytes,
                cpu: usage.cpu.map(|cpu| (cpu.user, cpu.system)),
            }]
        });
    }
}
