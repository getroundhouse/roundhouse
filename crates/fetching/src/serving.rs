use std::io::{self, Read as _, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

use flate2::Compression;
use flate2::write::GzEncoder;
use parking_lot::{Condvar, Mutex};

#[derive(Clone)]
pub struct Reply {
    status: &'static str,
    headers: Vec<String>,
    body: Vec<u8>,
    /// Longer than the body, for a body cut off in transit.
    claimed_bytes: Option<usize>,
    held: Option<(usize, Release)>,
}

impl Reply {
    /// The same answer with its length still said, and nothing after its headers.
    fn without_body(mut self) -> Self {
        self.claimed_bytes = Some(self.claimed_bytes.unwrap_or(self.body.len()));
        self.body = Vec::new();
        self.held = None;
        self
    }

    pub fn file(body: impl Into<Vec<u8>>) -> Self {
        Self::new("200 OK", Vec::new(), body.into())
    }

    /// A web page, which a browser shows rather than downloads.
    pub fn page(body: impl Into<Vec<u8>>) -> Self {
        Self::new("200 OK", vec!["Content-Type: text/html; charset=utf-8".to_string()], body.into())
    }

    pub fn gzipped(body: &[u8]) -> io::Result<Self> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(body)?;
        Ok(Self::new("200 OK", vec!["Content-Encoding: gzip".to_string()], encoder.finish()?))
    }

    pub fn redirect(to: &str) -> Self {
        Self::new("302 Found", vec![format!("Location: {to}")], Vec::new())
    }

    /// A web page answered with `status`, such as `403 Forbidden`.
    pub fn page_with(status: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self { status, ..Self::page(body) }
    }

    pub fn partial(body: impl Into<Vec<u8>>) -> Self {
        Self::new("206 Partial Content", Vec::new(), body.into())
    }

    pub fn cut_off(body: impl Into<Vec<u8>>, claimed_bytes: usize) -> Self {
        Self { claimed_bytes: Some(claimed_bytes), ..Self::file(body) }
    }

    /// Held after `after` bytes of its body until the test lets it go with the [`Release`].
    pub fn held_after(mut self, after: usize) -> (Self, Release) {
        let release = Release::default();
        self.held = Some((after, release.clone()));
        (self, release)
    }

    fn new(status: &'static str, headers: Vec<String>, body: Vec<u8>) -> Self {
        Self { status, headers, body, claimed_bytes: None, held: None }
    }
}

#[derive(Clone, Default)]
pub struct Release(Arc<(Mutex<bool>, Condvar)>);

impl Release {
    pub fn now(&self) {
        let (released, changed) = &*self.0;
        *released.lock() = true;
        changed.notify_all();
    }

    fn wait(&self) {
        let (released, changed) = &*self.0;
        let mut released = released.lock();
        while !*released {
            changed.wait(&mut released);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Asked(String),
    Released(String),
}

pub struct Server {
    pub base: String,
    events: Arc<Mutex<Vec<Event>>>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Server {
    pub fn asked(&self) -> Vec<String> {
        let asked = |event: &Event| match event {
            Event::Asked(path) => Some(path.clone()),
            Event::Released(_) => None,
        };
        self.events.lock().iter().filter_map(asked).collect()
    }

    pub fn events(&self) -> Vec<Event> {
        self.events.lock().clone()
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().clone()
    }
}

/// Serves each path's replies in turn, then its last one from then on, and a 404 for any other path. Each connection is
/// read on a separate thread, since a browser opens connections ahead of what it asks, and sends nothing on some, which
/// asked for nothing.
pub fn serve(paths: Vec<(String, Vec<Reply>)>) -> io::Result<Server> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let base = format!("http://{}", listener.local_addr()?);
    let (events, requests) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())));
    let (log, whole) = (Arc::clone(&events), Arc::clone(&requests));
    let answered = Arc::new(Mutex::new(vec![0; paths.len()]));
    let paths = Arc::new(paths);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let (paths, answered, log, whole) =
                (Arc::clone(&paths), Arc::clone(&answered), Arc::clone(&log), Arc::clone(&whole));
            // The client may hang up as soon as it has read enough.
            std::thread::spawn(move || {
                let Ok(request) = read_request(&mut stream) else { return };
                if request.is_empty() {
                    return;
                }
                let target = request.split_whitespace().nth(1).unwrap_or_default();
                let path = target.trim_start_matches('/').split('?').next().unwrap_or_default().to_string();
                let reply = match paths.iter().position(|(served, _)| *served == path) {
                    Some(at) => {
                        let replies = &paths[at].1;
                        let mut answered = answered.lock();
                        answered[at] += 1;
                        replies[(answered[at] - 1).min(replies.len() - 1)].clone()
                    }
                    None => Reply::new("404 Not Found", Vec::new(), Vec::new()),
                };
                // A HEAD is answered with what the file's headers would be, and no body.
                let reply = if request.starts_with("HEAD ") { reply.without_body() } else { reply };
                log.lock().push(Event::Asked(path.clone()));
                whole.lock().push(request);
                let _ = answer(&mut stream, &reply, || log.lock().push(Event::Released(path)));
            });
        }
    });
    Ok(Server { base, events, requests })
}

/// Port 1, which the system never gives a test that asks for a port, so a connection is refused. A port bound and let
/// go could be given to another test's server, and one held without listening isn't refused on a Mac.
pub const NOWHERE: &str = "http://127.0.0.1:1";

fn read_request(stream: &mut TcpStream) -> io::Result<String> {
    let (mut request, mut buffer) = (Vec::new(), [0; 4096]);
    while !request.ends_with(b"\r\n\r\n") {
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..read]);
    }
    Ok(String::from_utf8_lossy(&request).to_string())
}

fn answer(stream: &mut TcpStream, reply: &Reply, released: impl FnOnce()) -> io::Result<()> {
    let length = reply.claimed_bytes.unwrap_or(reply.body.len());
    write!(stream, "HTTP/1.1 {}\r\nContent-Length: {length}\r\nConnection: close\r\n", reply.status)?;
    for header in &reply.headers {
        write!(stream, "{header}\r\n")?;
    }
    stream.write_all(b"\r\n")?;
    let Some((after, release)) = &reply.held else { return stream.write_all(&reply.body) };
    let after = (*after).min(reply.body.len());
    stream.write_all(&reply.body[..after])?;
    stream.flush()?;
    release.wait();
    released();
    stream.write_all(&reply.body[after..])
}
