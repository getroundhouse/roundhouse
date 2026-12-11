use crate::conversation::{FromVoice, ToVoice, Voice};

/// Says on `given` what it's told to do, and reads out what `says` sends.
pub(super) struct FakeVoice {
    pub(super) given: flume::Sender<ToVoice>,
    pub(super) says: flume::Receiver<FromVoice>,
}

impl Voice for FakeVoice {
    type Said = FromVoice;

    fn act(&mut self, what: ToVoice) {
        let _ = self.given.send(what);
    }

    fn said(&self) -> flume::Receiver<FromVoice> {
        self.says.clone()
    }

    fn read(&mut self, said: FromVoice) -> Option<FromVoice> {
        Some(said)
    }
}
