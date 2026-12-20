//! Coordinates one recording. Only this thread publishes updates, including while a sentence is being finished.

use std::time::Instant;

use opentelemetry::global;
use opentelemetry::trace::{Status, TraceContextExt as _, Tracer as _};

use super::buffer::{Buffer, MAX_SAMPLES};
use super::finishing::{Finished, Finishing, Next, Submission};
use super::progress::Progress;
use super::recording::{Cancelled, Input, Update};
use super::sentences::Sentences;
use super::transcript::Transcript;
use crate::{DictationError, Ending, Engine, Heard, Hints, Language, Listening, Samples, Session};

/// `None` if the recording was cancelled.
pub(super) fn hear(
    engine: &dyn Engine,
    hints: &Hints,
    language: Language,
    input: &Buffer,
    updates: &flume::Sender<Update>,
    cancelled: &Cancelled,
) -> Result<Option<Ending>, DictationError> {
    let Session { live, finalizer } = engine.session(hints, language);
    std::thread::scope(|scope| {
        let hearing = Hearing {
            live,
            sentences: Sentences::new(engine.longest_piece().min(Samples(MAX_SAMPLES))),
            finishing: Finishing::start(scope, finalizer, cancelled, input.progress.as_deref())?,
            progress: input.progress.as_deref(),
            transcript: Transcript::new(hints),
            updates,
            cancelled,
        };
        let result = global::tracer("dictation").in_span("recognition.live", |context| {
            let result = hearing.run(input);
            if matches!(result, Err(DictationError::Engine(_))) {
                context.span().set_status(Status::error("engine"));
            }
            result
        });
        // Release capture before joining a sentence still in the model if live recognition failed.
        if result.is_err() {
            input.end(Input::Cancel);
        }
        result
    })
}

struct Hearing<'e> {
    live: Box<dyn Listening + 'e>,
    sentences: Sentences,
    finishing: Finishing,
    transcript: Transcript<'e>,
    progress: Option<&'e Progress>,
    updates: &'e flume::Sender<Update>,
    cancelled: &'e Cancelled,
}

impl Hearing<'_> {
    fn run(mut self, input: &Buffer) -> Result<Option<Ending>, DictationError> {
        loop {
            let next = self.finishing.next(input)?;
            if self.cancelled.is_set() {
                return Ok(None);
            }
            match next {
                Next::Input(Input::Audio(audio)) => {
                    let started = self.progress.map(|_| Instant::now());
                    let heard = self.live.hear(&audio)?;
                    let through = self.live.heard_through();
                    if let (Some(p), Some(started)) = (self.progress, started) {
                        p.processed(audio.len(), through, started.elapsed());
                    }
                    let changed = !heard.is_empty();
                    self.sentences.audio(&audio, heard, through);
                    if changed {
                        self.publish(None, &[]);
                    }
                    self.schedule()?;
                }
                Next::Input(Input::Stop) => return self.stop().map(Some),
                Next::Input(Input::Lost(error)) => {
                    self.stop()?;
                    return Err(error.into());
                }
                Next::Input(Input::Backlog) => return Err(DictationError::AudioBacklog),
                Next::Input(Input::Cancel) => return Ok(None),
                Next::Finished(finished) => self.publish(Some(finished), &[]),
            }
        }
    }

    fn stop(mut self) -> Result<Ending, DictationError> {
        // Flush the live decoder immediately, even if an earlier sentence is still being heard whole.
        self.sentences.stop(self.live.finish()?);
        // The last sentence can take much longer. Its wait belongs to dictation.finish alone.
        opentelemetry::Context::current().span().end();
        self.publish(None, &[]);
        self.schedule()?;
        while let Some(finished) = self.finishing.wait()? {
            self.publish(Some(finished), &[]);
        }
        self.publish(None, &[]);
        Ok(self.transcript.ending())
    }

    fn schedule(&mut self) -> Result<(), DictationError> {
        while let Some(mut sentence) = self.sentences.next() {
            loop {
                if self.cancelled.is_set() {
                    return Ok(());
                }
                match self.finishing.submit(sentence)? {
                    Submission::Queued => break,
                    Submission::Waiting { finished, sentence: waiting } => {
                        self.publish(Some(finished), &waiting.live);
                        sentence = waiting;
                    }
                }
            }
        }
        Ok(())
    }

    /// A sentence waiting for room is between the submitted sentences and the words still being spoken.
    fn publish(&mut self, finished: Option<Finished>, waiting: &[Heard]) {
        let live = self.finishing.live().chain(waiting).chain(self.sentences.live());
        if let Some(update) = self.transcript.update(finished, live) {
            if let Some(p) = self.progress {
                p.published(matches!(&update, Update::Transcript { live, .. } if !live.is_empty()));
            }
            self.cancelled.send_unless_set(self.updates, update);
        }
    }
}
