use parking_lot::Mutex;
use tokio::sync::oneshot;

type Paused<T> = (oneshot::Sender<T>, oneshot::Receiver<()>);

/// Where a test holds the hub once, with what it had just decided.
#[derive(Default)]
pub(super) struct Pause<T>(Mutex<Option<Paused<T>>>);

impl<T> Pause<T> {
    pub(super) fn next(&self) -> (oneshot::Receiver<T>, oneshot::Sender<()>) {
        let (send, received) = oneshot::channel();
        let (resume, resumed) = oneshot::channel();
        *self.0.lock() = Some((send, resumed));
        (received, resume)
    }

    pub(super) async fn hold(&self, value: T) {
        let pause = self.0.lock().take();
        if let Some((send, resume)) = pause {
            let _ = send.send(value);
            let _ = resume.await;
        }
    }
}
