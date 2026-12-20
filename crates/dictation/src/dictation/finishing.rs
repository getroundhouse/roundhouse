//! One worker hears a recording's whole sentences in order, so the next reply always replaces
//! the oldest pending sentence's live words.

use std::collections::VecDeque;
use std::thread::{Builder, Scope};
use std::time::Instant;

use opentelemetry::trace::{Span as _, Status, Tracer as _};
use opentelemetry::{Context, KeyValue, global};

use super::buffer::{Buffer, MAX_SAMPLES};
use super::joins::Ends;
use super::progress::Progress;
use super::recording::{Cancelled, Input};
use super::sentences::Sentence;
use crate::{EngineError, Finalizer, Heard};

type ResultText = Result<String, EngineError>;

struct Pending {
    live: Vec<Heard>,
    ends: Ends,
    samples: usize,
}

pub(super) struct Finished {
    pub(super) live: Vec<Heard>,
    pub(super) ends: Ends,
    pub(super) heard: String,
}

pub(super) struct Finishing {
    requests: flume::Sender<Vec<f32>>,
    replies: flume::Receiver<ResultText>,
    pending: VecDeque<Pending>,
    samples: usize,
}

pub(super) enum Submission {
    Queued,
    /// Publish the oldest result before trying the waiting sentence again.
    Waiting {
        finished: Finished,
        sentence: Sentence,
    },
}

pub(super) enum Next {
    Input(Input),
    Finished(Finished),
}

impl Finishing {
    pub(super) fn start<'s>(
        scope: &'s Scope<'s, '_>,
        mut finalizer: Finalizer<'s>,
        cancelled: &'s Cancelled,
        progress: Option<&'s Progress>,
    ) -> Result<Self, EngineError> {
        // Bounded by the duration of the audio in flight, since sentences can vary greatly in length.
        let (requests, work) = flume::unbounded::<Vec<f32>>();
        let (answers, replies) = flume::unbounded();
        let parent = Context::current();
        Builder::new()
            .name("dictation-sentences".into())
            .spawn_scoped(scope, move || {
                let _active = parent.attach();
                super::priority::prioritize_speech();
                while let Ok(audio) = work.recv() {
                    if cancelled.is_set() || answers.is_disconnected() {
                        break;
                    }
                    let result = match progress {
                        Some(p) => finalize(p, &audio, &mut finalizer),
                        None => finalizer(&audio),
                    };
                    let failed = result.is_err();
                    if answers.send(result).is_err() || failed {
                        break;
                    }
                }
            })
            .map_err(|e| EngineError(format!("couldn't start hearing sentences: {e}")))?;
        Ok(Self { requests, replies, pending: VecDeque::new(), samples: 0 })
    }

    pub(super) fn live(&self) -> impl Iterator<Item = &Heard> {
        self.pending.iter().flat_map(|pending| &pending.live)
    }

    /// At most one microphone buffer of audio may be in flight, including the running call.
    pub(super) fn submit(&mut self, sentence: Sentence) -> Result<Submission, EngineError> {
        let samples = sentence.audio.len();
        if self.samples + samples > MAX_SAMPLES
            && let Some(finished) = self.wait()?
        {
            return Ok(Submission::Waiting { finished, sentence });
        }
        let Sentence { audio, live, ends } = sentence;
        // If the worker has exited, read its earlier replies and the error that stopped it in order.
        let _ = self.requests.send(audio);
        self.samples += samples;
        self.pending.push_back(Pending { live, ends, samples });
        Ok(Submission::Queued)
    }

    pub(super) fn wait(&mut self) -> Result<Option<Finished>, EngineError> {
        let Some(pending) = self.pending.pop_front() else { return Ok(None) };
        let heard = self.replies.recv().map_err(|_| stopped())??;
        Ok(Some(self.complete(pending, heard)))
    }

    /// A finished sentence must wake live recognition even if no more audio arrives.
    pub(super) fn next(&mut self, input: &Buffer) -> Result<Next, EngineError> {
        let Some(pending) = self.pending.pop_front() else { return Ok(Next::Input(input.next())) };
        loop {
            match self.replies.try_recv() {
                Ok(result) => return Ok(Next::Finished(self.complete(pending, result?))),
                Err(flume::TryRecvError::Disconnected) => return Err(stopped()),
                Err(flume::TryRecvError::Empty) => {}
            }
            if let Some(next) = input.take() {
                self.pending.push_front(pending);
                return Ok(Next::Input(next));
            }
            // The selector can see the worker disconnect just after it checked an empty queue.
            // Let try_recv above check for a last reply before declaring the worker stopped.
            let reply = flume::Selector::new().recv(input.ready(), |_| None).recv(&self.replies, Result::ok).wait();
            if let Some(result) = reply {
                return Ok(Next::Finished(self.complete(pending, result?)));
            }
        }
    }

    fn complete(&mut self, pending: Pending, heard: String) -> Finished {
        self.samples -= pending.samples;
        Finished { live: pending.live, ends: pending.ends, heard }
    }
}

fn finalize(progress: &Progress, audio: &[f32], finalizer: &mut Finalizer<'_>) -> ResultText {
    let mut span = global::tracer("dictation").start("recognition.finalize");
    progress.finalizing();
    let started = Instant::now();
    let result = finalizer(audio);
    match &result {
        Ok(text) => {
            let empty = !super::joins::has_words(text);
            progress.finalized(started.elapsed(), empty);
            span.set_attribute(KeyValue::new("dictation.empty", empty));
        }
        Err(_) => span.set_status(Status::error("engine")),
    }
    result
}

fn stopped() -> EngineError {
    EngineError("dictation stopped hearing sentences".into())
}

#[cfg(test)]
mod tests {
    use super::{Buffer, Cancelled, Ends, Finishing, MAX_SAMPLES, Next, Sentence, Submission, VecDeque, stopped};
    use crate::EngineError;

    fn sentence(samples: usize) -> Sentence {
        Sentence { audio: vec![0.0; samples], live: Vec::new(), ends: Ends::Unmarked }
    }

    #[test]
    fn the_budget_counts_audio_until_its_reply_is_taken_and_preserves_the_waiting_sentence() {
        let cancelled = Cancelled::default();
        std::thread::scope(|scope| {
            let finalizer = Box::new(|audio: &[f32]| Ok(audio.len().to_string()));
            let mut worker = Finishing::start(scope, finalizer, &cancelled, None).unwrap();
            let third = MAX_SAMPLES / 3;
            for samples in [third, third - 1, third + 1] {
                assert!(matches!(worker.submit(sentence(samples)).unwrap(), Submission::Queued));
            }
            let Submission::Waiting { finished, sentence } = worker.submit(sentence(1)).unwrap() else {
                panic!("one extra sample should have to wait");
            };
            assert_eq!(finished.heard, third.to_string());
            assert!(matches!(worker.submit(sentence).unwrap(), Submission::Queued));
            for samples in [third - 1, third + 1, 1] {
                assert_eq!(worker.wait().unwrap().unwrap().heard, samples.to_string());
            }
            assert!(worker.wait().unwrap().is_none());
        });
    }

    #[test]
    fn a_worker_that_exits_early_only_loses_the_unanswered_sentence() {
        let input = Buffer::new(None);
        let (requests, _work) = flume::unbounded();
        let (answers, replies) = flume::unbounded();
        let mut worker = Finishing { requests, replies, pending: VecDeque::new(), samples: 0 };
        for samples in 1..=2 {
            assert!(matches!(worker.submit(sentence(samples)).unwrap(), Submission::Queued));
        }
        answers.send(Ok("First.".into())).unwrap();
        drop(answers);

        let Next::Finished(first) = worker.next(&input).unwrap() else { panic!("expected the first sentence") };
        assert_eq!(first.heard, "First.");
        assert_eq!(worker.next(&input).err(), Some(stopped()));
    }

    #[test]
    fn a_failed_sentence_keeps_its_error_and_earlier_results_even_if_more_work_was_submitted() {
        let cancelled = Cancelled::default();
        let error = EngineError("couldn't decode".into());
        std::thread::scope(|scope| {
            let finalizer = Box::new(|audio: &[f32]| match audio.len() {
                1 => Ok("First.".to_owned()),
                2 => Err(error.clone()),
                _ => panic!("nothing should run after failure"),
            });
            let mut worker = Finishing::start(scope, finalizer, &cancelled, None).unwrap();
            for samples in 1..=3 {
                assert!(matches!(worker.submit(sentence(samples)).unwrap(), Submission::Queued));
            }
            assert_eq!(worker.wait().unwrap().unwrap().heard, "First.");
            assert_eq!(worker.wait().err(), Some(error.clone()));
        });
    }
}
