/// Only macOS reports the Bluetooth switch we wait for.
pub(crate) fn wait<T>(_: &mut now_playing::Paused, _: &flume::Receiver<T>) -> Option<T> {
    None
}
