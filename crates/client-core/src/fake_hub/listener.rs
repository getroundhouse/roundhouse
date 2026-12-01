//! Keeps a fake hub's listener alive for its fixture's lifetime.

use std::io::ErrorKind;
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use super::{World, serve::serve_connection};

/// Polling a nonblocking listener lets the fixture wake it to stop, even if its socket path has gone.
const ACCEPT_INTERVAL: Duration = Duration::from_millis(2);

/// Closes the listener and disconnects its clients when dropped.
#[must_use = "keep the listener alive for as long as the fake hub is needed"]
pub struct Serving(Option<(flume::Sender<()>, JoinHandle<()>)>);

/// Listens on a socket of the fixture's own until the returned guard is dropped.
pub fn serve(socket: &Path, mut world: World) -> Serving {
    let listener = UnixListener::bind(socket)
        .unwrap_or_else(|error| panic!("could not bind the fake hub at {}: {error}", socket.display()));
    listener
        .set_nonblocking(true)
        .unwrap_or_else(|error| panic!("could not make the fake hub's listener nonblocking: {error}"));
    world.record_open_approvals();
    world.listed_at = world.rev();
    let (stop, running) = flume::bounded(0);
    let thread = std::thread::spawn(move || accept(listener, &running, &Arc::new(world)));
    Serving(Some((stop, thread)))
}

impl Drop for Serving {
    fn drop(&mut self) {
        if let Some((stop, thread)) = self.0.take() {
            drop(stop);
            if let Err(panic) = thread.join()
                && !std::thread::panicking()
            {
                std::panic::resume_unwind(panic);
            }
        }
    }
}

fn accept(listener: UnixListener, running: &flume::Receiver<()>, world: &Arc<World>) {
    let mut clients = Vec::<Client>::new();
    let result = loop {
        if running.is_disconnected() {
            break Ok(());
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Err(error) = stream.set_nonblocking(false) {
                    break Err(error);
                }
                clients.retain(|client| client.socket.strong_count() != 0);
                let stream = Arc::new(stream);
                let socket = Arc::downgrade(&stream);
                let world = world.clone();
                let requests = std::thread::spawn(move || serve_connection(&world, &stream));
                clients.push(Client { socket, requests });
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                if running.recv_timeout(ACCEPT_INTERVAL) != Err(flume::RecvTimeoutError::Timeout) {
                    break Ok(());
                }
            }
            Err(error) => break Err(error),
        }
    };
    drop(listener);
    for client in &clients {
        if let Some(socket) = client.socket.upgrade() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
    world.held_replies.let_go();
    for client in clients {
        let _ = client.requests.join();
    }
    world.held_list.let_go();
    if let Err(error) = result {
        panic!("the fake hub could not accept a connection: {error}");
    }
}

struct Client {
    socket: Weak<UnixStream>,
    requests: JoinHandle<()>,
}

#[cfg(test)]
mod tests {
    use super::{World, serve};
    use std::io::ErrorKind;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    /// Allows the client's reader thread to observe the closed socket on a busy machine.
    const DISCONNECT_TIMEOUT: Duration = Duration::from_secs(5);

    #[test]
    fn dropping_the_fixture_closes_its_listener_and_connections() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("hub");
        let serving = serve(&socket, World::default());
        let client = crate::Connection::connect(&socket, "test").unwrap();

        drop(serving);

        assert_eq!(UnixStream::connect(&socket).unwrap_err().kind(), ErrorKind::ConnectionRefused);
        waiting::thread::until(DISCONNECT_TIMEOUT, "the fake hub to disconnect its client", || {
            client.is_disconnected()
        });
    }
}
