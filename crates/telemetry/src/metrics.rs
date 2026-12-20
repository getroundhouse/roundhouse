use std::time::Duration;

use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::error::OTelSdkResult;
use opentelemetry_sdk::metrics::data::ResourceMetrics;
use opentelemetry_sdk::metrics::exporter::PushMetricExporter;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider, Temporality};

use crate::export::Lines;

pub(crate) fn provider(resource: Resource, lines: Lines) -> SdkMeterProvider {
    let reader = PeriodicReader::builder(lines).with_interval(Duration::from_secs(2)).build();
    SdkMeterProvider::builder().with_resource(resource).with_reader(reader).build()
}

impl PushMetricExporter for Lines {
    fn export(&self, metrics: &ResourceMetrics) -> impl Future<Output = OTelSdkResult> + Send {
        std::future::ready(self.append(serde_json::to_vec(&ExportMetricsServiceRequest::from(metrics))))
    }

    fn temporality(&self) -> Temporality {
        // Don't keep writing the last recording's measurements while the app is idle.
        Temporality::Delta
    }

    fn force_flush(&self) -> OTelSdkResult {
        Ok(())
    }

    fn shutdown_with_timeout(&self, _: Duration) -> OTelSdkResult {
        Ok(())
    }
}
