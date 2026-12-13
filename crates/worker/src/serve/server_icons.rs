//! Resolve a run's advertised icons without holding up its tool calls or output. Only the image reaches the hub.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use http_body_util::{BodyExt as _, Full, Limited};
use hyper::Request;
use hyper::header::CONTENT_TYPE;
use hyper::http::uri::Scheme;
use protocol::attachment::MediaType;
use protocol::capability::setup::ServerIcon;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tool_server_http::{Names, Tls, is_private};

/// Bound the worker's open connections, even when many agents are starting at once.
static CONNECTIONS: Semaphore = Semaphore::const_new(4);
/// Five seconds lets a slow host serve a small image without tying up a connection for a full MCP request.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(5);
/// Up to sixteen servers giving four different sizes or themes each.
const MAX_REQUESTS: usize = 64;
const MAX_IMAGE_BYTES: usize = (ServerIcon::MAX_SRC_BYTES - 64) * 3 / 4;

#[derive(Default)]
pub(super) struct Icons {
    tls: Arc<Tls>,
    fetching: JoinSet<(String, Option<String>)>,
    /// An entry without an image is pending or failed. Ask for each URL at most once in a run.
    cache: HashMap<String, Option<String>>,
}

impl Icons {
    pub(super) async fn received(&mut self) -> Option<()> {
        while let Some(fetched) = self.fetching.join_next().await {
            if let Ok((url, Some(image))) = fetched {
                self.cache.insert(url, Some(image));
                return Some(());
            }
        }
        None
    }

    /// The adapter or proxy has checked the URLs against the origin the server was reached at.
    pub(super) fn inline(&mut self, icons: &mut Arc<[ServerIcon]>) {
        if icons.iter().all(|icon| icon.src.starts_with("data:")) {
            return;
        }
        *icons = icons
            .iter()
            .filter_map(|icon| {
                if icon.src.starts_with("data:") {
                    return Some(icon.clone());
                }
                let src = self.image(&icon.src)?;
                Some(ServerIcon { src, ..icon.clone() })
            })
            .collect();
    }

    fn image(&mut self, url: &str) -> Option<String> {
        if let Some(cached) = self.cache.get(url) {
            return cached.clone();
        }
        if self.cache.len() >= MAX_REQUESTS {
            return None;
        }
        self.cache.insert(url.to_owned(), None);
        let (tls, url) = (self.tls.clone(), url.to_owned());
        self.fetching.spawn(async move {
            let image = download(&CONNECTIONS, fetch(&tls, &url)).await;
            (url, image)
        });
        None
    }
}

async fn download(connections: &Semaphore, request: impl Future<Output = Option<String>>) -> Option<String> {
    let _permit = connections.acquire().await.ok()?;
    tokio::time::timeout(DOWNLOAD_TIMEOUT, request).await.ok()?
}

/// No server key, cookies, redirects or second DNS lookup. A private address is never an icon source.
async fn fetch(tls: &Tls, url: &str) -> Option<String> {
    let request = Request::get(url).body(Full::default()).ok()?;
    if request.uri().scheme() != Some(&Scheme::HTTPS) {
        return None;
    }
    let addresses = Names::System.at(request.uri()).await.ok()?;
    if addresses.is_empty() || addresses.iter().any(|address| is_private(address.ip())) {
        return None;
    }
    let response = tool_server_http::send(tls, addresses, request).await.ok()?;
    if response.status() != hyper::StatusCode::OK {
        return None;
    }
    let (head, body) = response.into_parts();
    let content = match head.headers.get(CONTENT_TYPE) {
        Some(header) => header.to_str().ok()?.split(';').next()?.trim(),
        None => "",
    };
    let bytes = Limited::new(body, MAX_IMAGE_BYTES).collect().await.ok()?.to_bytes();
    image(content, &bytes)
}

fn image(content: &str, bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let kind = MediaType::sniff(bytes);
    let generic = content.is_empty() || content.eq_ignore_ascii_case("application/octet-stream");
    let jpg = kind == MediaType::Jpeg && content.eq_ignore_ascii_case("image/jpg");
    if !kind.is_image() || !(generic || jpg || content.eq_ignore_ascii_case(kind.mime())) {
        return None;
    }
    let src = format!("data:{};base64,{}", kind.mime(), STANDARD.encode(bytes));
    let icon = ServerIcon { src, theme: None, sizes: Vec::new() };
    icon.mime_type()?;
    Some(icon.src)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn waiting_for_another_servers_icon_does_not_spend_the_download_timeout() {
        let connections = Semaphore::new(1);
        let held = connections.acquire().await.unwrap();
        let image = download(&connections, async { Some("image".to_owned()) });
        tokio::pin!(image);
        assert!(tokio::time::timeout(DOWNLOAD_TIMEOUT * 2, &mut image).await.is_err());
        drop(held);
        assert_eq!(image.await.as_deref(), Some("image"));
    }

    #[test]
    fn a_downloaded_image_keeps_its_theme_and_size_but_never_its_url() {
        let mut images = Icons::default();
        let origin = "https://example.org";
        let url = format!("{origin}/image");
        let source = json!({"src":url, "theme":"dark", "sizes":["24x24"]});
        let mut icons = ServerIcon::at_origin(&[source], origin);
        images.cache.insert(url, image("image/png", b"\x89PNG\r\n\x1a\n"));

        images.inline(&mut icons);

        assert_eq!(icons[0].src, "data:image/png;base64,iVBORw0KGgo=");
        assert_eq!(icons[0].theme.as_deref(), Some("dark"));
        assert_eq!(icons[0].sizes, ["24x24"]);
    }

    #[test]
    fn a_download_must_be_a_supported_image_small_enough_to_send_inline() {
        assert!(image("text/html", b"login").is_none());
        assert!(image("image/png", b"").is_none());
        let mut bytes = b"<svg/>".to_vec();
        bytes.resize(MAX_IMAGE_BYTES, b' ');
        assert!(image("image/png", &bytes).is_none());
        assert!(image("text/html", &bytes).is_none());
        assert!(image("", &bytes).is_some());
        assert!(image("application/octet-stream", &bytes).is_some());
        assert!(image("image/svg+xml", &bytes).is_some());
        bytes.push(b' ');
        assert!(image("image/svg+xml", &bytes).is_none());
    }
}
