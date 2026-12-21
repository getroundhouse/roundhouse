use client_core::{ClientError, refusals};
use gpui_kit::App;
use protocol::client::ErrorCode;
use protocol::model::{Account, HeldLogin};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const YEAR_MS: i64 = 365 * DAY_MS;
/// A month, so there's time to make a new token.
const WARNS_AT_MOST_MS: i64 = 30 * DAY_MS;

pub(super) const ABOUT: &str = "Connect, renew or disconnect accounts on this hub. Sign in with ChatGPT for Codex, \
                                paste a token for Claude Code or use the machine’s login. Default account, Automatic, \
                                reserve usage, models, intelligence levels, effort, model speeds, Skip Claude’s safety checks \
                                and Allow Codex apps.";

pub(super) const DISCONNECT_PLAN: &str = "The hub will forget this sign-in and ask ChatGPT to revoke it. A running \
                                          chat may keep working until its access expires. Reconnect the account or \
                                          move its chats to keep using them. If this is the default, choose another \
                                          account for new chats.";

pub(super) fn disconnect_asks(name: &str) -> String {
    format!("Disconnect {name}?")
}

pub(super) const DISCONNECT_SAYS: &str = "The hub forgets its token, so connecting it again takes pasting one again. \
                                          Agents running under it go on until they stop. The token isn't revoked, \
                                          so it still works wherever else it's kept. Chats on it can't start until \
                                          you reconnect it or move them, and if it's a default account, new chats \
                                          can't either until you reconnect it or choose another default.";

pub(super) const NO_HUB_TO_DISCONNECT: &str = "Couldn't disconnect it: there's no hub to ask.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) enum Standing {
    /// It ends after its row starts to warn of it, so only its card says when, or the hub doesn't know when.
    Held(Option<String>),
    EndingSoon(String),
    Ended(String),
    Disconnected,
}

/// A twelfth of how long it lasts before it ends, and at most a month, so one that lasts a week isn't a warning from
/// the moment it's connected.
pub(super) fn warns_from_ms(held: &HeldLogin) -> Option<i64> {
    let ends_at_ms = held.ends_at_ms?;
    let lasts_ms = ends_at_ms.saturating_sub(held.connected_at_ms).max(0);
    Some(ends_at_ms - (lasts_ms / 12).min(WARNS_AT_MOST_MS))
}

pub(in super::super) fn standing(held: Option<&HeldLogin>, now_ms: i64, cx: &App) -> Standing {
    let Some(held) = held else { return Standing::Disconnected };
    let (Some(ends_at_ms), Some(warns_from_ms)) = (held.ends_at_ms, warns_from_ms(held)) else {
        return Standing::Held(None);
    };
    let Some(on) = look::date(ends_at_ms, cx) else { return Standing::Held(None) };
    if ends_at_ms <= now_ms {
        return Standing::Ended(format!("Ended on {on}"));
    }
    if now_ms < warns_from_ms {
        return Standing::Held(Some(format!("Ends {on}")));
    }
    // By the calendar, so it says the same day as the date beside it.
    Standing::EndingSoon(match look::days_apart(now_ms, ends_at_ms, cx) {
        Some(0) => "Ends today".to_string(),
        Some(1) => "Ends tomorrow".to_string(),
        Some(days) => format!("Ends in {days} days, on {on}"),
        None => format!("Ends {on}"),
    })
}

/// `None` until they have, and for accounts last used before the hub kept that, since the two can't be told apart.
pub(in super::super) fn last_used(account: &Account, now_ms: i64, cx: &App) -> Option<String> {
    let day = look::day_ago(account.used_at_ms?, now_ms, cx)?;
    Some(format!("Last used {day}"))
}

/// `None` for one that lasts no whole number of days.
pub(in super::super) fn lasting(lasts_ms: i64) -> Option<String> {
    let (count, unit) = match lasts_ms {
        ..=0 => return None,
        _ if lasts_ms % YEAR_MS == 0 => (lasts_ms / YEAR_MS, "year"),
        _ if lasts_ms % DAY_MS == 0 => (lasts_ms / DAY_MS, "day"),
        _ => return None,
    };
    Some(if count == 1 { format!("a {unit}") } else { format!("{count} {unit}s") })
}

pub(super) fn refused(e: &ClientError, renewing: bool) -> String {
    let conflict = matches!(e, ClientError::Api(api) if api.code == ErrorCode::Conflict);
    match e {
        _ if conflict && renewing => {
            "Another account holds this token already. Make a new one for this account.".to_string()
        }
        _ if conflict => "This token is connected already, under another name.".to_string(),
        e if e.is_not_found() => refusals::gone("account"),
        e => refusals::couldnt("connect it", e),
    }
}

pub(super) fn disconnect_failed(e: &ClientError) -> String {
    if e.is_not_found() {
        return refusals::gone("account");
    }
    refusals::couldnt("disconnect it", e)
}
