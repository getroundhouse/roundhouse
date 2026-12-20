use std::sync::Arc;

use opentelemetry::global::{self, BoxedSpan};
use opentelemetry::trace::{Span as _, Status, TraceContextExt as _, Tracer as _};
use opentelemetry::{ContextGuard, KeyValue};

use super::progress::{INTERVAL, Progress, Waiting};

/// Held by the field until it lets go of this recording, including the wait for its last words.
/// Dropping the sender wakes the observer even if a model call never returns.
#[derive(Default)]
pub struct Diagnostics {
    progress: Option<Arc<Progress>>,
    done: Option<flume::Sender<()>>,
    finish: Option<BoxedSpan>,
}

impl Diagnostics {
    pub(super) fn watch(progress: Option<&Arc<Progress>>) -> Self {
        let Some(progress) = progress else { return Self::default() };
        let (done, over) = flume::bounded(0);
        let watching = progress.clone();
        let observer = std::thread::Builder::new().name("dictation-progress".into()).spawn(move || {
            let mut previous = Waiting::default();
            while let Err(flume::RecvTimeoutError::Timeout) = over.recv_timeout(INTERVAL) {
                watching.snapshot(Some(&mut previous));
            }
        });
        if observer.is_err() {
            let _active = progress.context.clone().attach();
            tracing::warn!(name: "dictation.observer_failed", "Couldn't watch dictation progress");
        }
        Self { progress: Some(progress.clone()), done: Some(done), finish: None }
    }

    /// Correlates synchronous log events. Never keep the guard across an await.
    pub fn enter(&self) -> Option<ContextGuard> {
        self.progress.as_ref().map(|p| p.context.clone().attach())
    }

    pub fn received(&self) {
        if let Some(p) = &self.progress {
            p.received();
        }
    }

    pub fn applied(&self) {
        if let Some(p) = &self.progress {
            p.applied();
        }
    }

    pub fn inserted(&self) {
        if let Some(p) = &self.progress {
            p.inserted();
        }
    }

    pub fn stopped(&mut self) {
        if let Some(p) = &self.progress {
            self.finish = Some(global::tracer("dictation").start_with_context("dictation.finish", &p.context));
            let _active = self.enter();
            tracing::info!(name: "dictation.stopped", "Waiting for the last words");
        }
    }

    pub fn failed(&self, kind: &'static str) {
        if let Some(p) = &self.progress {
            p.context.span().set_status(Status::error(kind));
        }
    }

    pub fn end(&mut self, outcome: &'static str) {
        self.done.take();
        if let Some(mut finish) = self.finish.take() {
            finish.end();
        }
        if let Some(p) = self.progress.take() {
            p.context.span().set_attribute(KeyValue::new("dictation.outcome", outcome));
            p.snapshot(None);
            p.context.span().end();
        }
    }
}
