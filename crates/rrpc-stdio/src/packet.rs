use std::time::Duration;

use rrpc_core::{Error, Result};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::timeout;

pub(crate) const CHUNK: usize = 16384;

pub(crate) enum Packet {
    Open(u64),
    Data(u64, Vec<u8>),
    Credit(u64),
    Close(u64),
}

async fn receive<R: AsyncRead + Unpin>(rx: &mut R, tag: u8) -> std::io::Result<Packet> {
    let id = rx.read_u64().await?;
    match tag {
        1 => Ok(Packet::Open(id)),
        2 => {
            let len = usize::from(rx.read_u16().await?);
            if !(1..=CHUNK).contains(&len) {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            let mut data = vec![0; len];
            rx.read_exact(&mut data).await?;
            Ok(Packet::Data(id, data))
        }
        3 => Ok(Packet::Credit(id)),
        4 => Ok(Packet::Close(id)),
        _ => Err(std::io::ErrorKind::InvalidData.into()),
    }
}

pub(crate) async fn read<R: AsyncRead + Unpin>(rx: &mut R, limit: Duration) -> Result<Packet> {
    let tag = rx.read_u8().await.map_err(|_| Error::Disconnected)?;
    timeout(limit, receive(rx, tag)).await.map_err(|_| Error::Timeout)?.map_err(|_| Error::Malformed)
}

pub(crate) async fn write<W: AsyncWrite + Unpin>(tx: &mut W, packet: Packet) -> std::io::Result<()> {
    let (tag, id) = match &packet {
        Packet::Open(id) => (1, *id),
        Packet::Data(id, _) => (2, *id),
        Packet::Credit(id) => (3, *id),
        Packet::Close(id) => (4, *id),
    };
    tx.write_u8(tag).await?;
    tx.write_u64(id).await?;
    if let Packet::Data(_, bytes) = packet {
        tx.write_u16(u16::try_from(bytes.len()).map_err(|_| std::io::ErrorKind::InvalidData)?).await?;
        tx.write_all(&bytes).await?;
    }
    tx.flush().await
}
