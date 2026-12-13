//! A recording's whole sentences are heard in order by one worker. Each sentence keeps its own reply
//! with the live words that reply replaces.

use std::collections::VecDeque;
use std::thread::{Builder, Scope};

use super::buffer::{Buffer, MAX_SAMPLES};
use super::joins::Ends;
use super::recording::{Cancelled, Input};
use super::sentences::Sentence;
use crate::{EngineError, Finalizer, Heard};

type ResultText = Result<String, EngineError>;

struct Request {
    audio: Vec<f32>,
    answer: flume::Sender<ResultText>,
}

struct Pending {
    live: Vec<Heard>,
    ends: Ends,
    samples: usize,
    reply: flume::Receiver<ResultText>,
}

pub(super) struct Finished {
    pub(super) live: Vec<Heard>,
    pub(super) ends: Ends,
    pub(super) heard: String,
}

pub(super) struct Finishing {
    requests: flume::Sender<Request>,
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
    ) -> Result<Self, EngineError> {
        // Bounded by the duration of the audio in flight, since sentences can vary greatly in length.
        let (requests, work) = flume::unbounded::<Request>();
        Builder::new()
            .name("dictation-sentences".into())
            .spawn_scoped(scope, move || {
                super::priority::prioritize_speech();
                while let Ok(Request { audio, answer }) = work.recv() {
                    if cancelled.is_set() || answer.is_disconnected() {
                        break;
                    }
                    let result = finalizer(&audio);
                    let failed = result.is_err();
                    if answer.send(result).is_err() || failed {
                        break;
                    }
                }
            })
            .map_err(|e| EngineError(format!("couldn't start hearing sentences: {e}")))?;
        Ok(Self { requests, pending: VecDeque::new(), samples: 0 })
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
        let (answer, reply) = flume::bounded(1);
        // A worker that failed has closed the channel. Read replies in order so that failure reaches
        // the caller before this disconnected reply, along with any preceding successes.
        let _ = self.requests.send(Request { audio, answer });
        self.samples += samples;
        self.pending.push_back(Pending { live, ends, samples, reply });
        Ok(Submission::Queued)
    }

    pub(super) fn wait(&mut self) -> Result<Option<Finished>, EngineError> {
        let Some(pending) = self.pending.pop_front() else { return Ok(None) };
        let heard = pending.reply.recv().map_err(|_| stopped())??;
        Ok(Some(self.complete(pending, heard)))
    }

    /// A finished sentence must wake live recognition even if no more audio arrives.
    pub(super) fn next(&mut self, input: &Buffer) -> Result<Next, EngineError> {
        let Some(pending) = self.pending.pop_front() else { return Ok(Next::Input(input.next())) };
        loop {
            match pending.reply.try_recv() {
                Ok(result) => return Ok(Next::Finished(self.complete(pending, result?))),
                Err(flume::TryRecvError::Disconnected) => return Err(stopped()),
                Err(flume::TryRecvError::Empty) => {}
            }
            if let Some(next) = input.take() {
                self.pending.push_front(pending);
                return Ok(Next::Input(next));
            }
            let result = flume::Selector::new().recv(input.ready(), |_| None).recv(&pending.reply, Some).wait();
            if let Some(result) = result {
                let heard = result.map_err(|_| stopped())??;
                return Ok(Next::Finished(self.complete(pending, heard)));
            }
        }
    }

    fn complete(&mut self, pending: Pending, heard: String) -> Finished {
        self.samples -= pending.samples;
        Finished { live: pending.live, ends: pending.ends, heard }
    }
}

fn stopped() -> EngineError {
    EngineError("dictation stopped hearing sentences".into())
}

#[cfg(test)]
mod tests {
    use super::{Cancelled, Ends, Finishing, MAX_SAMPLES, Sentence, Submission};
    use crate::EngineError;

    fn sentence(samples: usize) -> Sentence {
        Sentence { audio: vec![0.0; samples], live: Vec::new(), ends: Ends::Unmarked }
    }

    #[test]
    fn the_budget_counts_audio_until_its_reply_is_taken_and_preserves_the_waiting_sentence() {
        let cancelled = Cancelled::default();
        std::thread::scope(|scope| {
            let finalizer = Box::new(|audio: &[f32]| Ok(audio.len().to_string()));
            let mut worker = Finishing::start(scope, finalizer, &cancelled).unwrap();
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
    fn a_failed_sentence_keeps_its_error_and_earlier_results_even_if_more_work_was_submitted() {
        let cancelled = Cancelled::default();
        let error = EngineError("couldn't decode".into());
        std::thread::scope(|scope| {
            let finalizer = Box::new(|audio: &[f32]| match audio.len() {
                1 => Ok("First.".to_owned()),
                2 => Err(error.clone()),
                _ => panic!("nothing should run after failure"),
            });
            let mut worker = Finishing::start(scope, finalizer, &cancelled).unwrap();
            for samples in 1..=3 {
                assert!(matches!(worker.submit(sentence(samples)).unwrap(), Submission::Queued));
            }
            assert_eq!(worker.wait().unwrap().unwrap().heard, "First.");
            assert_eq!(worker.wait().err(), Some(error.clone()));
        });
    }
}
