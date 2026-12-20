use std::time::Duration;

use rrpc_core::{Error, Result, Side};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub(crate) fn parity(side: Side) -> u8 {
    match side {
        Side::Initiator => 0,
        Side::Responder => 1,
    }
}

/// Read while writing so even two one-byte pipes can make progress.
pub(crate) async fn confirm(
    rx: &mut (impl AsyncRead + Unpin),
    tx: &mut (impl AsyncWrite + Unpin),
    side: Side,
    profile: &str,
    within: Duration,
) -> Result<()> {
    let len = u8::try_from(profile.len()).map_err(|_| Error::Incompatible)?;
    let header = [parity(side), len];
    let write = async {
        tx.write_all(&header).await.map_err(|_| Error::Disconnected)?;
        tx.write_all(profile.as_bytes()).await.map_err(|_| Error::Disconnected)?;
        tx.flush().await.map_err(|_| Error::Disconnected)
    };
    let read = async {
        // Reject a different length before waiting for the rest of the identifier.
        for byte in [parity(side) ^ 1, len].into_iter().chain(profile.bytes()) {
            if rx.read_u8().await.map_err(|_| Error::Disconnected)? != byte {
                return Err(Error::Incompatible);
            }
        }
        Ok(())
    };
    tokio::time::timeout(within, async { tokio::try_join!(write, read).map(drop) }).await.map_err(|_| Error::Timeout)?
}

#[cfg(test)]
mod tests {
    use tokio::io::{duplex, split};

    use super::*;

    const WITHIN: Duration = Duration::from_secs(2);

    async fn handshake(left: &str, right: &str, side: Side) -> (Result<()>, Result<()>) {
        let (a, b) = duplex(1);
        let ((mut ar, mut aw), (mut br, mut bw)) = (split(a), split(b));
        tokio::join!(
            confirm(&mut ar, &mut aw, Side::Initiator, left, WITHIN),
            confirm(&mut br, &mut bw, side, right, WITHIN)
        )
    }

    #[tokio::test(start_paused = true)]
    async fn the_preface_is_side_length_and_the_complete_identifier() {
        let mut input = &b"\x01\x10example/1/rrpc/2"[..];
        let mut sent = Vec::new();
        confirm(&mut input, &mut sent, Side::Initiator, "example/1/rrpc/2", WITHIN).await.unwrap();
        assert_eq!(sent, b"\x00\x10example/1/rrpc/2");
    }

    #[tokio::test(start_paused = true)]
    async fn the_preface_makes_progress_one_byte_at_a_time() {
        let id = "example/1/rrpc/2";
        assert_eq!(handshake(id, id, Side::Responder).await, (Ok(()), Ok(())));
    }

    #[tokio::test(start_paused = true)]
    async fn a_different_protocol_side_or_preface_is_refused_before_dispatch() {
        let a = "example/1/rrpc/2";
        for (b, side) in [
            ("example/2/rrpc/2", Side::Responder),
            ("example/1/rrpc/1", Side::Responder),
            ("example/1", Side::Responder),
            (a, Side::Initiator),
        ] {
            let (left, right) = handshake(a, b, side).await;
            assert_eq!(left, Err(Error::Incompatible));
            assert_eq!(right, Err(Error::Incompatible));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_peer_cannot_hold_negotiation_open() {
        let (a, _silent) = duplex(64);
        let (mut rx, mut tx) = split(a);
        let result = confirm(&mut rx, &mut tx, Side::Initiator, "example/1", WITHIN).await;
        assert_eq!(result, Err(Error::Timeout));
    }
}
