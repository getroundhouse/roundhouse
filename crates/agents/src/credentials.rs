//! One sequence of credential observations per adapter run. Only the adapter knows when a
//! request starts and what confirms delivery. Neither operation takes a credential or an error.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use protocol::event::EventBody;
use protocol::event::diagnostic::{Completion, Report, Route, Stage};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::AgentOutput;

pub(crate) struct CredentialReports {
    attempts: u32,
    sink: Option<Arc<Sink>>,
}

struct Sink {
    output: mpsc::Sender<AgentOutput>,
    lost: AtomicBool,
}

pub(crate) struct Attempt {
    pub(crate) number: u32,
    began: Instant,
    sink: Option<Arc<Sink>>,
}

impl CredentialReports {
    pub(crate) fn new(output: Option<mpsc::Sender<AgentOutput>>) -> Self {
        Self { attempts: 0, sink: output.map(|output| Arc::new(Sink { output, lost: AtomicBool::default() })) }
    }

    pub(crate) fn gap(&self) {
        if let Some(sink) = &self.sink {
            sink.gap();
        }
    }

    pub(crate) fn requested(&mut self, route: Route, can_reuse: Option<bool>) -> Attempt {
        self.attempts = self.attempts.saturating_add(1);
        let attempt = Attempt { number: self.attempts, began: Instant::now(), sink: self.sink.clone() };
        if let Some(sink) = &self.sink {
            sink.send(Report::CredentialRequested { attempt: attempt.number, route, can_reuse });
        }
        attempt
    }
}

impl Attempt {
    pub(crate) fn completed(self, supply: Option<u64>, stage: Stage, result: Completion) {
        let elapsed_ms = u64::try_from(self.began.elapsed().as_millis()).unwrap_or(u64::MAX);
        if let Some(sink) = self.sink {
            sink.send(Report::HelperCompleted { attempt: self.number, supply, stage, result, elapsed_ms });
        }
    }
}

impl Sink {
    fn send(&self, fact: Report) {
        if let Err(mpsc::error::TrySendError::Full(_)) = self.output.try_send(event(fact)) {
            self.gap();
        }
    }

    fn gap(&self) {
        if !self.lost.swap(true, Ordering::Relaxed) {
            // Once coverage is incomplete, one durable marker suffices for the rest of this run.
            let output = self.output.clone();
            tokio::spawn(async move {
                let _ = output.send(event(Report::HelperGap {})).await;
            });
            tracing::warn!(name:"agent.credential_unreported","Credential reporting lost an observation");
        }
    }
}

fn event(fact: Report) -> AgentOutput {
    AgentOutput::event(EventBody::Diagnostic { fact: Box::new(fact) }, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_saturated_output_reports_a_gap_without_waiting_for_the_reader() {
        let (output, mut events) = mpsc::channel(1);
        let mut reports = CredentialReports::new(Some(output));
        for attempt in 1..=4 {
            assert_eq!(reports.requested(Route::LaunchCache, None).number, attempt);
        }
        drop(reports);
        assert!(events.recv().await.is_some());
        let gap = events.recv().await.unwrap().recorded().unwrap();
        assert!(matches!(gap,protocol::event::EventBody::Diagnostic{fact,..} if *fact==Report::HelperGap{}));
        assert!(events.recv().await.is_none());
    }
}
