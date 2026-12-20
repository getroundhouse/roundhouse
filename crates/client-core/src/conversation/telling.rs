use protocol::model::{Ending, MessageId, SpokenThrough};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VoiceText(pub u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToVoice {
    /// More of `text`, which starts `at` bytes into it, as the voice's own `say` takes it.
    Say { text: VoiceText, at: usize, more: String },
    /// All of `text` has been given.
    End(VoiceText),
    /// Drop whatever's still to play.
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FromVoice {
    /// Everything in `text` up to `through` has been heard.
    Heard { text: VoiceText, through: usize },
    /// All of `text` has been heard.
    Finished(VoiceText),
    /// It stopped, as asked or after a failure: `cut` is the text being read and how far it had been heard, and
    /// `never_started` the texts after it.
    Stopped { cut: Option<(VoiceText, usize)>, never_started: Vec<VoiceText> },
    /// It can't read `text` at all, as while its files are still being fetched.
    Unread(VoiceText),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToHub {
    Speaking(SpokenThrough),
    Heard { message: MessageId, ending: Ending },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    Voice(ToVoice),
    Hub(ToHub),
}
