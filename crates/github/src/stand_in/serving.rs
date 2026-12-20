use std::sync::Arc;

use parking_lot::Mutex;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};

use super::script::{Answering, chosen};
use super::{Answer, Script};

/// Serves until it's dropped, which ends every answer it's still giving and frees its port.
pub struct StandIn {
    api: String,
    asked: Arc<Mutex<Vec<String>>>,
    asked_count: watch::Receiver<usize>,
    serving: JoinHandle<()>,
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

impl StandIn {
    pub async fn start(users: Vec<(&'static str, Answer)>) -> Self {
        Self::with(Script { users, ..Script::default() }).await
    }

    pub async fn with(script: Script) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let answering = Arc::new(Mutex::new(Answering::of(script)));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (count, asked_count) = watch::channel(0);
        let count = Arc::new(count);
        let kept = asked.clone();
        // The loop holds each answer's task, so the answers end as the loop does.
        let serving = tokio::spawn(async move {
            let mut answers = JoinSet::new();
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                answers.spawn(answer(stream, answering.clone(), kept.clone(), count.clone()));
                while answers.try_join_next().is_some() {}
            }
        });
        StandIn { api, asked, asked_count, serving }
    }

    pub fn api(&self) -> String {
        self.api.clone()
    }

    /// Each request's line and headers, lowercased, and then its body as it came.
    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().clone()
    }

    pub async fn until_asked(&self, count: usize) {
        self.asked_count.clone().wait_for(|asked| *asked >= count).await.unwrap();
    }
}

async fn answer(
    mut stream: TcpStream,
    answering: Arc<Mutex<Answering>>,
    asked: Arc<Mutex<Vec<String>>>,
    count: Arc<watch::Sender<usize>>,
) {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        if stream.read(&mut byte).await.unwrap() == 0 {
            return;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).unwrap();
    let lowercase = head.to_lowercase();
    let length =
        lowercase.lines().find_map(|line| line.strip_prefix("content-length: ")).map_or(0, |n| n.parse().unwrap());
    let mut body = vec![0; length];
    stream.read_exact(&mut body).await.unwrap();
    let body = String::from_utf8(body).unwrap();
    let mut answer = chosen(&mut answering.lock(), &head, &body);
    asked.lock().push(format!("{lowercase}{body}"));
    count.send_modify(|count| *count += 1);
    while let Answer::After(gate, then) = answer {
        gate.opened().await;
        answer = *then;
    }
    let Answer::With { status, headers, body } = answer else {
        std::future::pending::<()>().await;
        return;
    };
    // JSON, as the API's answers are, unless the answer names its content type, as git's do.
    let json = !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("content-type"));
    let headers = headers.into_iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect::<Vec<_>>().concat();
    let kind = if json { "content-type: application/json\r\n" } else { "" };
    let written = format!(
        "HTTP/1.1 {status} Made Up\r\n{kind}{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(written.as_bytes()).await.unwrap();
    stream.shutdown().await.unwrap();
}
