use std::io;
use std::net::Ipv4Addr;
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

/// A command shows its key as soon as it connects.
const KEY_WITHIN: Duration = Duration::from_secs(2);

pub struct Listener {
    tcp: TcpListener,
    key: Uuid,
}

/// Something that showed the key, and waits for its answer.
pub struct Asked(TcpStream);

impl Listener {
    pub async fn bind() -> io::Result<Self> {
        Ok(Self { tcp: TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?, key: Uuid::new_v4() })
    }

    /// What [`ask`](crate::ask) takes. Whoever has it can have the credential.
    pub fn handle(&self) -> io::Result<String> {
        Ok(format!("{}:{}", self.tcp.local_addr()?.port(), self.key))
    }

    /// The next to ask. Anything without the key is dropped with no answer.
    pub async fn asked(&self) -> io::Result<Asked> {
        loop {
            let (mut stream, _) = self.tcp.accept().await?;
            let mut shown = [0; 16];
            let read = tokio::time::timeout(KEY_WITHIN, stream.read_exact(&mut shown)).await;
            if matches!(read, Ok(Ok(_))) && &shown == self.key.as_bytes() {
                return Ok(Asked(stream));
            }
        }
    }
}

impl Asked {
    pub async fn answer(&mut self, answer: &[u8]) -> io::Result<()> {
        let length = u32::try_from(answer.len()).map_err(io::Error::other)?;
        self.0.write_u32(length).await?;
        self.0.write_all(answer).await
    }

    /// For a command that says what became of its answer.
    pub fn into_stream(self) -> TcpStream {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WITHIN: Duration = Duration::from_secs(10);

    async fn ask(handle: String) -> io::Result<Vec<u8>> {
        tokio::task::spawn_blocking(move || crate::ask(&handle, WITHIN).map(|(answer, _)| answer)).await.unwrap()
    }

    #[tokio::test]
    async fn only_what_has_the_key_is_answered() {
        let listener = Listener::bind().await.unwrap();
        let handle = listener.handle().unwrap();
        let (port, _) = handle.split_once(':').unwrap();
        let strangers = format!("{port}:{}", Uuid::new_v4());

        let answering = async { listener.asked().await.unwrap().answer(b"made up").await.unwrap() };
        let asking = async {
            assert!(ask(strangers).await.is_err());
            ask(handle.clone()).await.unwrap()
        };
        let ((), ours) = tokio::join!(answering, asking);

        assert_eq!(ours, b"made up");
        for wrong in ["", "made up", "1", "99999:x"] {
            assert!(ask(wrong.to_owned()).await.is_err(), "{wrong}");
        }
    }
}
