//! A server's own advertised artwork. Only inline images travel beyond the worker.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use http::Uri;
use http::uri::Scheme;
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ServerIcon {
    #[n(1)]
    pub src: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(3)]
    pub sizes: Vec<String>,
}

impl ServerIcon {
    pub const MAX_COUNT: usize = 4;
    /// Enough for a small raster or vector mark in a data URI, with light and dark variants at two densities.
    pub const MAX_SRC_BYTES: usize = 96 * 1024;

    pub fn icons(values: &[Value]) -> Arc<[Self]> {
        Self::read(values, None)
    }

    /// Accept an HTTPS icon only at the reported endpoint's origin. The worker must inline it before reporting.
    pub fn at_origin(values: &[Value], origin: &str) -> Arc<[Self]> {
        Self::read(values, origin.parse().ok().as_ref())
    }

    fn read(values: &[Value], origin: Option<&Uri>) -> Arc<[Self]> {
        let icon = |value: &Value| {
            let src = source(value, origin)?;
            let theme = value["theme"].as_str().filter(|theme| matches!(*theme, "dark" | "light")).map(str::to_owned);
            let sizes = value["sizes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|size| size.len() <= 20)
                .take(8)
                .map(str::to_owned)
                .collect();
            let icon = Self { src, theme, sizes };
            if icon.src.starts_with("data:") {
                icon.bytes()?;
            }
            Some(icon)
        };
        values.iter().filter_map(icon).take(Self::MAX_COUNT).collect()
    }

    pub fn mime_type(&self) -> Option<&str> {
        let (header, _) = self.data()?;
        image_type(header.split(';').next()?)
    }

    pub fn bytes(&self) -> Option<Vec<u8>> {
        self.mime_type()?;
        let (header, body) = self.data()?;
        let body = percent_decode_str(body).collect::<Vec<_>>();
        if body.is_empty() {
            return None;
        }
        if header.ends_with(";base64") { STANDARD.decode(body).ok() } else { Some(body) }
    }

    fn data(&self) -> Option<(&str, &str)> {
        if self.src.len() > Self::MAX_SRC_BYTES {
            return None;
        }
        self.src.strip_prefix("data:")?.split_once(',')
    }
}

fn image_type(kind: &str) -> Option<&'static str> {
    ["image/png", "image/jpeg", "image/jpg", "image/svg+xml", "image/webp"]
        .into_iter()
        .find(|known| known.eq_ignore_ascii_case(kind))
}

/// MCP's mimeType fills a missing or generic type. Only the encoding affects how to read the bytes.
fn source(value: &Value, origin: Option<&Uri>) -> Option<String> {
    let src = value["src"].as_str()?;
    if src.len() > ServerIcon::MAX_SRC_BYTES {
        return None;
    }
    if !src.get(..5)?.eq_ignore_ascii_case("data:") {
        return origin.filter(|origin| same_origin(src, origin)).map(|_| src.to_owned());
    }
    let (header, body) = src[5..].split_once(',')?;
    let mut parts = header.split(';');
    let mut kind = parts.next()?;
    if kind.is_empty() || kind.eq_ignore_ascii_case("application/octet-stream") {
        kind = value["mimeType"].as_str()?;
    }
    let kind = image_type(kind)?;
    let base64 = parts.next_back().is_some_and(|part| part.eq_ignore_ascii_case("base64"));
    let encoding = if base64 { ";base64" } else { "" };
    Some(format!("data:{kind}{encoding},{body}"))
}

fn same_origin(src: &str, origin: &Uri) -> bool {
    if src.len() > 2048 || src.contains(['?', '#', '\\']) {
        return false;
    }
    let Ok(url) = src.parse::<Uri>() else { return false };
    let Some(source) = https_authority(&url) else { return false };
    https_authority(origin).is_some_and(|server| source.eq_ignore_ascii_case(server))
}

fn https_authority(url: &Uri) -> Option<&str> {
    let authority = url.authority()?.as_str();
    if url.scheme() != Some(&Scheme::HTTPS) || authority.contains('@') {
        return None;
    }
    Some(authority.strip_suffix(":443").unwrap_or(authority))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_server_can_offer_several_sizes_and_a_mark_for_each_theme() {
        let offered = [
            json!({"src":"data:image/jpeg;base64,@@@"}),
            json!({"src":"data:text/html;base64,AAAA"}),
            json!({"src":format!("data:image/png,{}", "x".repeat(ServerIcon::MAX_SRC_BYTES))}),
            json!({"src":"data:image/png;base64,iVBORw==","theme":"dark","sizes":["16x16","32x32"]}),
            json!({"src":"data:image/svg+xml;charset=utf-8,%3Csvg%2F%3E","theme":"light","sizes":["any"]}),
        ];
        let icons = ServerIcon::icons(&offered);
        assert_eq!(icons.len(), 2);
        assert_eq!(icons[0].sizes, ["16x16", "32x32"]);
        assert_eq!(icons[0].theme.as_deref(), Some("dark"));
        assert_eq!(icons[0].bytes().unwrap(), b"\x89PNG");
        assert_eq!(icons[1].theme.as_deref(), Some("light"));
        assert_eq!(icons[1].mime_type(), Some("image/svg+xml"));
        assert_eq!(icons[1].bytes().unwrap(), b"<svg/>");
        let many = vec![offered[3].clone(); 30];
        assert_eq!(ServerIcon::icons(&many).len(), ServerIcon::MAX_COUNT);
    }

    #[test]
    fn a_missing_or_generic_image_type_can_come_from_the_icon_metadata() {
        let offered = [
            json!({"src":"data:;base64,iVBORw==","mimeType":"image/png"}),
            json!({"src":"data:application/octet-stream;base64,iVBORw==","mimeType":"image/png"}),
            json!({"src":"data:IMAGE/PNG;BASE64,iVBORw==","mimeType":"image/jpeg"}),
            json!({"src":"data:text/html;base64,iVBORw==","mimeType":"image/png"}),
        ];
        let icons = ServerIcon::icons(&offered);
        assert_eq!(icons.len(), 3);
        assert!(icons.iter().all(|icon| icon.src == "data:image/png;base64,iVBORw=="));
    }

    #[test]
    fn a_remote_icon_is_only_considered_at_the_servers_own_https_origin() {
        let offered = [
            "https://other.example.com/a",
            "https://docs.example.com:8000/a",
            "https://docs.example.com.example.org/a",
            "https://user@docs.example.com/a",
            "https://docs.example.com/a?token=x",
            "file:///a",
            "http://docs.example.com/a",
            "https://docs.example.com/icon.png",
        ]
        .map(|src| json!({"src":src}));
        assert!(ServerIcon::icons(&offered).is_empty());
        let icons = ServerIcon::at_origin(&offered, "https://docs.example.com");
        assert_eq!(icons.len(), 1);
        assert_eq!(icons[0].src, "https://docs.example.com/icon.png");
        assert_eq!(icons[0].bytes(), None);
        assert_eq!(icons, ServerIcon::at_origin(&offered, "https://Docs.example.com:443"));
        assert!(ServerIcon::at_origin(&offered, "http://docs.example.com").is_empty());
    }
}
