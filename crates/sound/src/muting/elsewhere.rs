//! On an iPhone or an iPad, the audio session the microphone is heard in silences what's playing.

pub(crate) const MUTES_OUTPUT: bool = false;

pub(crate) enum MutedOutput {}

pub(crate) fn mute_output() -> Option<MutedOutput> {
    None
}

pub(crate) fn output_restored() -> flume::Receiver<()> {
    let (answer, answered) = flume::bounded(1);
    let _ = answer.send(());
    answered
}
