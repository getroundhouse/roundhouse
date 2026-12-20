use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::transform::common::tonic::ResourceAttributesWithSchema;
use opentelemetry_proto::transform::trace::tonic::group_spans_by_resource_and_scope;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::error::OTelSdkResult;
use opentelemetry_sdk::trace::{BatchConfigBuilder, BatchSpanProcessor, SdkTracerProvider, SpanData, SpanExporter};

use crate::export::Lines;

pub(crate) fn provider(resource: &Resource, lines: Lines) -> SdkTracerProvider {
    let spans = Spans { lines, resource: resource.into() };
    // Export even a lone span promptly. The app can be suspended right after a recording.
    let config = BatchConfigBuilder::default().with_max_queue_size(256).with_max_export_batch_size(1).build();
    let processor = BatchSpanProcessor::builder(spans).with_batch_config(config).build();
    SdkTracerProvider::builder().with_resource(resource.clone()).with_span_processor(processor).build()
}

#[derive(Debug)]
struct Spans {
    lines: Lines,
    resource: ResourceAttributesWithSchema,
}

impl SpanExporter for Spans {
    fn export(&self, spans: Vec<SpanData>) -> impl Future<Output = OTelSdkResult> + Send {
        let resource_spans = group_spans_by_resource_and_scope(spans, &self.resource);
        std::future::ready(self.lines.append(serde_json::to_vec(&ExportTraceServiceRequest { resource_spans })))
    }
}
