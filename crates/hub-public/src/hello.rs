use hyper::body::Bytes;
use public_address::HubName;

const PAGE: &str = include_str!("hello.html");
/// It loads nothing and has no scripts.
pub(crate) const POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'";

/// What the hub's public address shows, so a person can see that they've reached it. Anyone can, so it says nothing of
/// the hub that isn't in the address.
pub(crate) fn page(hub: HubName) -> Bytes {
    let name = hub.to_string();
    // Two even lines where there's no room for one.
    let (start, end) = name.split_at(name.len() / 2);
    PAGE.replace("HUB", &format!("{start}<wbr />{end}")).into()
}
