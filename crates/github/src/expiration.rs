use jiff::fmt::strtime;

const WRITTEN: &str = "%Y-%m-%d %H:%M:%S %Q";

/// When a token ends, in milliseconds since the epoch, from GitHub's `github-authentication-token-expiration` header,
/// whose form GitHub doesn't document. It's been seen as `2027-02-11 08:00:00 UTC`, and this also reads an offset such
/// as `+0000` in place of the zone. `None` for anything else.
pub(super) fn ends_at_ms(said: &str) -> Option<i64> {
    let ends = strtime::parse(WRITTEN, said.trim()).and_then(|read| read.to_zoned_datetime()).ok()?;
    Some(ends.timestamp().as_millisecond())
}
