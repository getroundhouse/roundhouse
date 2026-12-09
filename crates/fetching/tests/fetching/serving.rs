use std::net::TcpStream;
use std::time::Duration;

use fetching::Fetcher;
use fetching::serving::{Reply, serve};

/// A browser opens connections ahead of what it asks, and sends nothing on some.
#[test]
fn a_connection_that_sends_nothing_isnt_said_as_asked() {
    let server = serve(vec![("feed".to_string(), vec![Reply::page("the feed")])]).unwrap();

    drop(TcpStream::connect(server.base.trim_start_matches("http://")).unwrap());
    Fetcher::new(Duration::from_secs(10)).bytes(&format!("{}/feed", server.base), 100).unwrap();

    assert_eq!(server.asked(), ["feed"]);
}
