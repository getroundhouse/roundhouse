use std::process::Stdio;
use std::sync::Arc;

use process::testing::WholeEnvironment;
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::TcpStream;
use tokio::process::Command;

/// A hello for a hostname with a space in it, which rustls refuses and quotes in a warning.
fn hello_with_a_bad_hostname() -> Vec<u8> {
    let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(RootCertStore::empty())
        .with_no_client_auth();
    let hostname = ServerName::try_from("a.stranger.example").unwrap();
    let mut client = ClientConnection::new(Arc::new(config), hostname).unwrap();
    let mut hello = Vec::new();
    client.write_tls(&mut hello).unwrap();
    let at = hello.windows(10).position(|bytes| bytes == b"a.stranger").unwrap();
    hello[at + 1] = b' ';
    hello
}

#[tokio::test]
async fn nothing_a_stranger_sends_reaches_the_programs_log() {
    let home = tempfile::tempdir().unwrap();
    let mut command = WholeEnvironment::for_a_test(home.path()).command(env!("CARGO_BIN_EXE_roundhouse-gateway"));
    // Nothing is at that relay, so iroh has something to complain about too.
    command.args(["--listen", "127.0.0.1:0", "--domain", "hubs.example", "--relay", "http://127.0.0.1:1"]);
    command.env("ROUNDHOUSE_LOG", "trace").stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut gateway = Command::from(command).kill_on_drop(true).spawn().unwrap();
    let mut log = BufReader::new(gateway.stdout.take().unwrap());
    let mut started = String::new();
    waiting::task::for_signal("the gateway to start", log.read_line(&mut started)).await.unwrap();
    let started: Value = serde_json::from_str(&started).unwrap();
    assert_eq!(started["event"], "gateway.started");

    let mut client = TcpStream::connect(started["fields"]["listen"].as_str().unwrap()).await.unwrap();
    client.write_all(&hello_with_a_bad_hostname()).await.unwrap();
    // It's let go after anything about it is logged.
    let let_go = waiting::task::for_signal("the gateway to let it go", client.read(&mut [0])).await;
    assert!(matches!(let_go, Ok(0) | Err(_)), "{let_go:?}");

    gateway.kill().await.unwrap();
    let (mut rest, mut errors) = (String::new(), String::new());
    log.read_to_string(&mut rest).await.unwrap();
    gateway.stderr.take().unwrap().read_to_string(&mut errors).await.unwrap();
    assert_eq!((rest.as_str(), errors.as_str()), ("", ""));
}
