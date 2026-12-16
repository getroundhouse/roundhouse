use std::time::Duration;

use rrpc_core::{Error, Result, Side};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub(crate) fn parity(side: Side) -> u8 {
    match side {
        Side::Initiator => 0,
        Side::Responder => 1,
    }
}

/// Version one only selects the multiplexer. Version two also confirms a profile.
/// Read while writing so even two one-byte pipes can make progress.
pub(crate) async fn confirm(
    rx: &mut (impl AsyncRead + Unpin),
    tx: &mut (impl AsyncWrite + Unpin),
    side: Side,
    profile: Option<&str>,
    within: Duration,
) -> Result<()> {
    let mut header = b"rrpc".to_vec();
    header.extend([if profile.is_some() { 2 } else { 1 }, parity(side)]);
    if let Some(id) = profile {
        header.push(u8::try_from(id.len()).map_err(|_| Error::Incompatible)?);
        header.extend(id.as_bytes());
    }
    let write = async {
        tx.write_all(&header).await.map_err(|_| Error::Disconnected)?;
        tx.flush().await.map_err(|_| Error::Disconnected)
    };
    let read = async {
        let mut expected = header.clone();
        expected[5] ^= 1;
        // Reject a different length before waiting for the rest of the identifier.
        for byte in expected {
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

    async fn handshake(left: Option<&str>, right: Option<&str>, side: Side) -> (Result<()>, Result<()>) {
        let (a, b) = duplex(1);
        let ((mut ar, mut aw), (mut br, mut bw)) = (split(a), split(b));
        tokio::join!(
            confirm(&mut ar, &mut aw, Side::Initiator, left, WITHIN),
            confirm(&mut br, &mut bw, side, right, WITHIN)
        )
    }

    #[tokio::test(start_paused = true)]
    async fn both_prefaces_make_progress_one_byte_at_a_time() {
        for id in [None, Some("example/1")] {
            assert_eq!(handshake(id, id, Side::Responder).await, (Ok(()), Ok(())));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_different_protocol_side_or_preface_is_refused_before_dispatch() {
        let a = Some("example/1");
        for (b, side) in [
            (Some("example/2"), Side::Responder),
            (Some("short"), Side::Responder),
            (None, Side::Responder),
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
        let result = confirm(&mut rx, &mut tx, Side::Initiator, Some("example/1"), WITHIN).await;
        assert_eq!(result, Err(Error::Timeout));
    }
}
