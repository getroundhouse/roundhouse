//! Local OTLP JSON until the hub collects it. Only the SDK's export threads open or write these files.

use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use opentelemetry::global;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::error::{OTelSdkError, OTelSdkResult};
use opentelemetry_sdk::metrics::SdkMeterProvider;
use opentelemetry_sdk::trace::SdkTracerProvider;

use crate::{metrics, traces};

pub(crate) type Open = fn(&Path) -> io::Result<File>;

pub(crate) struct Local {
    pub(crate) dir: PathBuf,
    pub(crate) open: Open,
}

struct Providers {
    traces: SdkTracerProvider,
    metrics: SdkMeterProvider,
}

static PROVIDERS: OnceLock<Providers> = OnceLock::new();

impl Local {
    pub(crate) fn start(self, service: &'static str) {
        PROVIDERS.get_or_init(|| {
            let resource = Resource::builder_empty().with_service_name(service).build();
            let file = |name| Lines { path: self.dir.join(name), open: self.open };
            let traces = traces::provider(&resource, file("traces.jsonl"));
            let metrics = metrics::provider(resource, file("metrics.jsonl"));
            global::set_tracer_provider(traces.clone());
            global::set_meter_provider(metrics.clone());
            Providers { traces, metrics }
        });
    }
}

/// Wait for pending exports before suspension. Call on a background thread.
pub fn flush() {
    if let Some(providers) = PROVIDERS.get() {
        let traces = providers.traces.force_flush();
        let metrics = providers.metrics.force_flush();
        if traces.is_err() || metrics.is_err() {
            // The exporter may already be shutting down. Keep this last report out of its queue.
            let _ = writeln!(io::stderr(), "couldn't flush all pending telemetry");
        }
    }
}

#[derive(Debug)]
pub(crate) struct Lines {
    path: PathBuf,
    open: Open,
}

impl Lines {
    // Each file has one writer. Keep the previous file even for a process that stays up for days.
    pub(crate) fn append(&self, line: serde_json::Result<Vec<u8>>) -> OTelSdkResult {
        let mut bytes = line.map_err(|_| OTelSdkError::InternalFailure("couldn't encode telemetry".into()))?;
        bytes.push(b'\n');
        crate::kept::make_room(&self.path, bytes.len() as u64)
            .and_then(|()| (self.open)(&self.path))
            .and_then(|mut file| file.write_all(&bytes))
            .map_err(|_| {
                // The app log is independent. Say it once even if the disk stays full.
                static WARNED: std::sync::Once = std::sync::Once::new();
                WARNED.call_once(|| {
                    tracing::warn!(name: "telemetry.write_failed", "Couldn't write local telemetry");
                });
                OTelSdkError::InternalFailure("couldn't write telemetry".into())
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_export_rotates_between_lines_and_a_failed_rotation_drops_the_batch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("traces.jsonl");
        let previous = crate::kept::moved_aside(&path);
        let lines = Lines { path: path.clone(), open: |p| File::options().create(true).append(true).open(p) };
        File::create(&path).unwrap().set_len(10 * 1024 * 1024).unwrap();
        std::fs::create_dir(&previous).unwrap();
        assert!(lines.append(Ok(b"{}".to_vec())).is_err());
        assert_eq!(path.metadata().unwrap().len(), 10 * 1024 * 1024);
        std::fs::remove_dir(&previous).unwrap();
        lines.append(Ok(b"{}".to_vec())).unwrap();
        assert_eq!(previous.metadata().unwrap().len(), 10 * 1024 * 1024);
        assert_eq!(std::fs::read(path).unwrap(), b"{}\n");
    }
}
