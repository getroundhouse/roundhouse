use std::io;
use std::ops::ControlFlow;
use std::time::Duration;

use phonon::{Phonon, PhononError, Speed};
use sound::{Played, Speakers, SpeakersError};

use super::parts::{Output, Voice};
use crate::reader::{Phrase, Reader};
use crate::{SpeakingError, TextId, Update};

/// Longer than the speakers take to play what they hold, so the end of a reply isn't cut off, and long enough that a
/// reply's next block doesn't open them again.
const CLOSE_AFTER: Duration = Duration::from_secs(1);

pub struct Speaking {
    commands: flume::Sender<Command>,
    updates: flume::Receiver<Update>,
}

enum Command {
    Say(TextId, usize, String),
    End(TextId),
    Stop,
    Speed(Speed),
}

impl Speaking {
    /// Loads the voice with `load` when it's first given something to say, and again after it failed.
    pub fn start(load: impl Fn() -> Result<Phonon, PhononError> + Send + 'static) -> io::Result<Self> {
        Self::start_with(load, Speakers::open, CLOSE_AFTER)
    }

    /// Opens the output at the voice's rate, and closes it after `close_after` with nothing playing.
    pub(crate) fn start_with<V: Voice + 'static, O: Output + 'static>(
        load: impl Fn() -> Result<V, PhononError> + Send + 'static,
        open: impl Fn(u32) -> Result<O, SpeakersError> + Send + 'static,
        close_after: Duration,
    ) -> io::Result<Self> {
        let (commands, taken) = flume::unbounded();
        let (said, updates) = flume::unbounded();
        std::thread::Builder::new().name("speaking".to_string()).spawn(move || {
            let mut thread = Thread {
                load: Box::new(load),
                open: Box::new(open),
                close_after,
                reader: Reader::default(),
                voice: None,
                speed: Speed::default(),
                said,
            };
            thread.run(&taken);
        })?;
        Ok(Self { commands, updates })
    }

    /// `more` starts `at` bytes into `text`. A text starts with what's given at 0, and what doesn't follow on from
    /// what's been given is dropped, such as the rest of a text stopped while it was still coming.
    pub fn say(&self, text: TextId, at: usize, more: &str) {
        let _ = self.commands.send(Command::Say(text, at, more.to_string()));
    }

    pub fn end(&self, text: TextId) {
        let _ = self.commands.send(Command::End(text));
    }

    /// Stops at once, and forgets every text, which [`Update::Stopped`] then says.
    pub fn stop(&self) {
        let _ = self.commands.send(Command::Stop);
    }

    /// Speaks at `speed` from the next phrase it makes on, including any of what it was given before.
    pub fn set_speed(&self, speed: Speed) {
        let _ = self.commands.send(Command::Speed(speed));
    }

    /// Each update goes to one receiver, so a clone of it takes updates from the other.
    pub fn updates(&self) -> flume::Receiver<Update> {
        self.updates.clone()
    }
}

struct Thread<V, O> {
    load: Box<dyn Fn() -> Result<V, PhononError> + Send>,
    open: Box<dyn Fn(u32) -> Result<O, SpeakersError> + Send>,
    close_after: Duration,
    reader: Reader,
    voice: Option<V>,
    speed: Speed,
    said: flume::Sender<Update>,
}

enum Event {
    Command(Command),
    Played(Played),
    Quiet,
    Gone,
}

enum Made {
    Played,
    Stopped,
    Failed(SpeakingError),
}

impl<V: Voice, O: Output> Thread<V, O> {
    fn run(&mut self, commands: &flume::Receiver<Command>) {
        let mut output = None;
        loop {
            while let Some(phrase) = self.reader.next() {
                self.make(&phrase, &mut output, commands);
            }
            match self.wait(commands, output.as_ref()) {
                Event::Command(command) => {
                    if self.take(command).is_break() {
                        self.stop(&mut output);
                    }
                }
                Event::Played(Played::Reached(mark)) => {
                    let heard = self.reader.reached(mark);
                    self.tell(heard);
                }
                // With nothing being read, an output that failed is only closed, and the next text opens it again.
                Event::Played(Played::Failed(_)) if !self.reader.is_reading() => output = None,
                Event::Played(Played::Failed(failure)) => self.fail(failure.into(), &mut output),
                Event::Quiet => output = None,
                Event::Gone => return,
            }
        }
    }

    fn wait(&self, commands: &flume::Receiver<Command>, output: Option<&O>) -> Event {
        let selector = flume::Selector::new().recv(commands, |command| command.map_or(Event::Gone, Event::Command));
        let Some(output) = output else { return selector.wait() };
        let selector = selector.recv(output.played(), |played| {
            Event::Played(played.unwrap_or_else(|_| Played::Failed(SpeakersError::Failed("it closed".to_string()))))
        });
        if self.reader.is_playing() {
            selector.wait()
        } else {
            selector.wait_timeout(self.close_after).unwrap_or(Event::Quiet)
        }
    }

    /// Takes a command, but a stop, which it leaves to its caller.
    fn take(&mut self, command: Command) -> ControlFlow<()> {
        match command {
            Command::Say(text, at, more) => self.reader.say(text, at, &more),
            Command::End(text) => self.reader.end(text),
            Command::Stop => return ControlFlow::Break(()),
            Command::Speed(speed) => self.set_speed(speed),
        }
        ControlFlow::Continue(())
    }

    /// Now if the voice is loaded, and once it is otherwise. One that can't keeps the speed it had, and reads on.
    fn set_speed(&mut self, speed: Speed) {
        if std::mem::replace(&mut self.speed, speed) == speed {
            return;
        }
        if let Some(voice) = &mut self.voice
            && let Err(e) = voice.set_speed(speed)
        {
            self.tell([Update::Failed(SpeakingError::Speed(e))]);
        }
    }

    fn make(&mut self, phrase: &Phrase, output: &mut Option<O>, commands: &flume::Receiver<Command>) {
        let mut open = match output.take() {
            Some(open) => open,
            // Nothing to play, and nothing playing before it, since the output is closed: it's heard at once.
            None if phrase.say.is_empty() => {
                let heard = self.reader.reached(phrase.mark);
                self.tell(heard);
                return;
            }
            None => match self.open() {
                Ok(open) => open,
                Err(failure) => return self.fail(failure, output),
            },
        };
        let made = self.play(phrase, &mut open, commands);
        *output = Some(open);
        match made {
            Made::Played => {}
            Made::Stopped => self.stop(output),
            Made::Failed(failure) => self.fail(failure, output),
        }
    }

    fn open(&mut self) -> Result<O, SpeakingError> {
        let rate = self.voice()?.sample_rate();
        Ok((self.open)(rate)?)
    }

    fn voice(&mut self) -> Result<&V, SpeakingError> {
        let voice = if let Some(voice) = self.voice.take() {
            voice
        } else {
            let mut voice = (self.load)().map_err(SpeakingError::Load)?;
            if self.speed != Speed::default() {
                voice.set_speed(self.speed).map_err(SpeakingError::Load)?;
            }
            voice
        };
        Ok(self.voice.insert(voice))
    }

    /// Plays `phrase`. Between each piece of the audio, it passes on what the output has reached and takes any command,
    /// so a stop cuts it short.
    fn play(&mut self, phrase: &Phrase, output: &mut O, commands: &flume::Receiver<Command>) -> Made {
        if !phrase.say.is_empty() {
            let speech = match self.voice() {
                Ok(voice) => voice.speak(&phrase.say),
                Err(failure) => return Made::Failed(failure),
            };
            match speech {
                Ok(speech) => {
                    for audio in speech {
                        if let Err(failure) = self.take_played(output) {
                            return Made::Failed(failure.into());
                        }
                        while let Ok(command) = commands.try_recv() {
                            if self.take(command).is_break() {
                                return Made::Stopped;
                            }
                        }
                        match audio {
                            Ok(audio) => output.play(&audio),
                            Err(e) => {
                                self.tell([Update::Failed(SpeakingError::Phrase(e))]);
                                break;
                            }
                        }
                    }
                }
                // A phrase the voice can't say is passed over, and what follows it is read.
                Err(e) => self.tell([Update::Failed(SpeakingError::Phrase(e))]),
            }
        }
        output.mark(phrase.mark);
        Made::Played
    }

    fn take_played(&mut self, output: &O) -> Result<(), SpeakersError> {
        for played in output.played().try_iter() {
            match played {
                Played::Reached(mark) => {
                    let heard = self.reader.reached(mark);
                    self.tell(heard);
                }
                Played::Failed(failure) => return Err(failure),
            }
        }
        Ok(())
    }

    fn stop(&mut self, output: &mut Option<O>) {
        if let Some(open) = output {
            open.stop();
            if self.take_played(open).is_err() {
                *output = None;
            }
        }
        let stopped = self.reader.stop();
        self.tell([stopped]);
    }

    fn fail(&mut self, failure: SpeakingError, output: &mut Option<O>) {
        *output = None;
        let stopped = self.reader.stop();
        self.tell([Update::Failed(failure), stopped]);
    }

    fn tell(&self, updates: impl IntoIterator<Item = Update>) {
        for update in updates {
            let _ = self.said.send(update);
        }
    }
}
