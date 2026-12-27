use rustls::server::Acceptor;
use tokio::io::{AsyncRead, AsyncReadExt as _};

/// How much it reads to find the hostname. A browser's hello with post-quantum keys is about 2 KB.
const LIMIT: usize = 16 * 1024;

/// The start of a client's TLS connection.
pub(crate) struct Hello {
    pub(crate) hostname: String,
    /// All that was read to find the hostname, which the hub has to get too.
    pub(crate) bytes: Vec<u8>,
}

impl Hello {
    /// `None` when what the client sends isn't TLS, or names no host.
    pub(crate) async fn read(client: &mut (impl AsyncRead + Unpin)) -> Option<Self> {
        let mut acceptor = Acceptor::default();
        let mut bytes = Vec::new();
        while bytes.len() < LIMIT {
            let before = bytes.len();
            if client.read_buf(&mut bytes).await.ok()? == 0 {
                return None;
            }
            let mut new = &bytes[before..];
            while !new.is_empty() {
                acceptor.read_tls(&mut new).ok()?;
                if let Some(accepted) = acceptor.accept().ok()? {
                    let hostname = accepted.client_hello().server_name()?.to_owned();
                    return Some(Self { hostname, bytes });
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rustls::crypto::aws_lc_rs;
    use rustls::pki_types::ServerName;
    use rustls::{ClientConfig, ClientConnection, RootCertStore};
    use tokio::io::AsyncWriteExt as _;

    use super::*;

    fn hello_for(server: &'static str) -> Vec<u8> {
        hello_offering(server, Vec::new())
    }

    fn hello_offering(server: &'static str, protocols: Vec<Vec<u8>>) -> Vec<u8> {
        let mut config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(RootCertStore::empty())
            .with_no_client_auth();
        config.alpn_protocols = protocols;
        let mut client = ClientConnection::new(Arc::new(config), ServerName::try_from(server).unwrap()).unwrap();
        let mut sent = Vec::new();
        client.write_tls(&mut sent).unwrap();
        sent
    }

    #[tokio::test]
    async fn a_hello_that_comes_in_pieces_gives_the_hostname_and_every_byte() {
        let sent = hello_for("OIDC.hub.example");
        // One byte at a time, since the pipe holds no more.
        let (mut client, mut gateway) = tokio::io::duplex(1);

        let (hello, written) = tokio::join!(Hello::read(&mut gateway), client.write_all(&sent));

        written.unwrap();
        let hello = hello.unwrap();
        assert_eq!(hello.hostname, "oidc.hub.example", "in lowercase, as a hub's name is");
        assert_eq!(hello.bytes, sent);
    }

    #[tokio::test]
    async fn a_client_that_names_no_host_is_let_go() {
        let sent = hello_for("oidc.hub.example");
        // Nothing else is wrong with it.
        let long = hello_offering("oidc.hub.example", vec![vec![b'a'; 200]; LIMIT / 200]);

        for (sent, what) in [
            (&b"GET / HTTP/1.1\r\nHost: oidc.hub.example\r\n\r\n"[..], "plain HTTP"),
            (&hello_for("192.0.2.1"), "a hello for an address"),
            (&sent[..sent.len() - 1], "a hello cut short"),
            (&long, "a hello longer than any client's"),
            (&[], "nothing"),
        ] {
            assert!(Hello::read(&mut &*sent).await.is_none(), "{what}");
        }
    }
}
