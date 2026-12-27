use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::time::{Instant, timeout_at};

/// How long a connection lasts from when it's accepted, and how many bytes it passes, counting both ways. Hubs serve
/// two small files here, so this is plenty for those, and too little to be worth abusing. A service that sends more, or
/// keeps a connection open, needs these raised.
const WITHIN: Duration = Duration::from_mins(1);
const LIMIT: u64 = 1024 * 1024;

const BUFFER: usize = 8 * 1024;

/// Copies both ways until each side has finished, either fails, or a limit is reached. Returns how many bytes it read.
pub(crate) async fn pass(
    client: (impl AsyncRead + Unpin, impl AsyncWrite + Unpin),
    hub: (impl AsyncRead + Unpin, impl AsyncWrite + Unpin),
    accepted: Instant,
) -> u64 {
    let read = AtomicU64::new(0);
    let both = async { tokio::try_join!(one_way(client.0, hub.1, &read), one_way(hub.0, client.1, &read)) };
    // However it ends, the connection is over and its bytes are counted.
    let _ = timeout_at(accepted + WITHIN, both).await;
    read.into_inner()
}

async fn one_way(
    mut from: impl AsyncRead + Unpin,
    mut to: impl AsyncWrite + Unpin,
    read: &AtomicU64,
) -> io::Result<()> {
    let mut buffer = vec![0; BUFFER];
    loop {
        let new = from.read(&mut buffer).await?;
        if new == 0 {
            return to.shutdown().await;
        }
        let new_bytes = new as u64;
        if read.fetch_add(new_bytes, Ordering::Relaxed) + new_bytes > LIMIT {
            return Err(io::ErrorKind::QuotaExceeded.into());
        }
        to.write_all(&buffer[..new]).await?;
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{DuplexStream, duplex, split};

    use super::*;

    /// A client's end, a hub's end, and the gateway passing between them.
    fn passing() -> (DuplexStream, DuplexStream, tokio::task::JoinHandle<u64>) {
        let ((client, from_client), (hub, from_hub)) = (duplex(BUFFER), duplex(BUFFER));
        (client, hub, tokio::spawn(pass(split(from_client), split(from_hub), Instant::now())))
    }

    #[tokio::test(start_paused = true)]
    async fn each_side_can_finish_while_the_other_still_sends() {
        let (mut client, mut hub, passing) = passing();
        let (mut asked, mut answered) = (String::new(), String::new());

        client.write_all(b"question").await.unwrap();
        client.shutdown().await.unwrap();
        hub.read_to_string(&mut asked).await.unwrap();
        hub.write_all(b"answer").await.unwrap();
        hub.shutdown().await.unwrap();
        client.read_to_string(&mut answered).await.unwrap();

        assert_eq!((asked.as_str(), answered.as_str()), ("question", "answer"));
        assert_eq!(passing.await.unwrap(), 14);
    }

    #[tokio::test]
    async fn a_connection_ends_once_both_ways_together_pass_too_much() {
        let (mut client, mut hub, passing) = passing();
        let half = LIMIT / 2;
        let mut asked = vec![0; usize::try_from(half).unwrap()];
        let question = asked.clone();
        let (sent, _) = tokio::join!(client.write_all(&question), hub.read_exact(&mut asked));
        sent.unwrap();
        let sending = tokio::spawn(async move { while hub.write_all(&[0; BUFFER]).await.is_ok() {} });
        let mut got = Vec::new();

        client.read_to_end(&mut got).await.unwrap();

        assert_eq!(got.len() as u64, LIMIT - half);
        assert!(passing.await.unwrap() > LIMIT);
        sending.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_connection_ends_once_its_time_is_up_and_still_counts_its_bytes() {
        let (mut client, mut hub, passing) = passing();
        let began = Instant::now();
        client.write_all(b"hello").await.unwrap();
        hub.read_exact(&mut [0; 5]).await.unwrap();

        assert_eq!(client.read(&mut [0]).await.unwrap(), 0);

        assert_eq!(began.elapsed(), WITHIN);
        assert_eq!(passing.await.unwrap(), 5);
    }
}
