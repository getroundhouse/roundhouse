use client_core::records::Snapshot;
use client_core::{Agents, ClientError, refusals};
use gpui_kit::{App, SharedString};
use protocol::client::ErrorCode;
use protocol::model::{Account, HeldLogin, Reserve};

use super::super::account_row::Tone;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const YEAR_MS: i64 = 365 * DAY_MS;
/// A month, so there's time to make a new token.
const WARNS_AT_MOST_MS: i64 = 30 * DAY_MS;

pub(super) const ABOUT: &str = "Connect, renew or disconnect accounts on this hub. Sign in with ChatGPT for Codex, \
                                paste a token for Claude Code or use the machine’s login.";

pub(super) const DISCONNECT_PLAN: &str = "The hub will forget this sign-in and ask ChatGPT to revoke it. A running \
                                          chat may keep working until its access expires. Reconnect the account or \
                                          move its chats to keep using them. If this is the default, choose another \
                                          account for new chats.";

pub(super) const NONE_ADDED: &str = "None yet. Connect an account to add its login to this hub.";

pub(super) const ADDED_SAYS: &str =
    "Logins kept by this hub. The default for each agent takes priority over machine credentials.";

pub(super) fn disconnect_asks(name: &str) -> String {
    format!("Disconnect {name}?")
}

pub(super) const DISCONNECT_SAYS: &str = "The hub forgets its token, so connecting it again takes pasting one again. \
                                          Agents running under it go on until they stop. The token isn't revoked, \
                                          so it still works wherever else it's kept. Chats on it can't start until \
                                          you reconnect it or move them, and if it's a default account, new chats \
                                          can't either until you reconnect it or choose another default.";

pub(super) const NO_LIMITS_YET: &str = "No limits heard of yet";

pub(super) const NO_HUB_TO_DISCONNECT: &str = "Couldn't disconnect it: there's no hub to ask.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Standing {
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

pub(super) fn standing(held: Option<&HeldLogin>, now_ms: i64, cx: &App) -> Standing {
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

pub(super) fn how(records: &Snapshot, account: &Account, agents: &Agents) -> Option<String> {
    let kind = account.login_agent.and_then(|kind| agents.of(kind)).map(|agent| agent.name.clone());
    let identity = records.account_identity(account);
    let parts: Vec<String> = [kind, identity.plan, identity.login].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Says {
    Standing(String, Tone),
    /// By window, such as `5h`, as a percentage, with what the account keeps back of its week.
    Limits(Vec<(SharedString, u8, Option<Reserve>)>),
    NoLimitsYet,
    /// Every limit heard has started again.
    Nothing,
}

pub(super) fn on_plan(records: &Snapshot, account: &Account) -> bool {
    account.login_agent.and_then(|kind| records.agents().of(kind)).and_then(|agent| agent.sign_in)
        == Some(protocol::model::AgentSignIn::ChatGpt)
}

pub(super) fn says(records: &Snapshot, account: &Account, standing: Option<&Standing>, now_ms: i64) -> Says {
    match standing {
        Some(Standing::EndingSoon(said)) => return Says::Standing(said.clone(), Tone::Warning),
        Some(Standing::Ended(said)) => return Says::Standing(said.clone(), Tone::Problem),
        Some(Standing::Disconnected) => return Says::Standing("Disconnected".to_string(), Tone::Plain),
        Some(Standing::Held(_)) | None => {}
    }
    if on_plan(records, account) {
        return Says::Standing("Using ChatGPT plan".to_string(), Tone::Plain);
    }
    let heard = records.account_limits(account).0;
    if heard.is_empty() {
        return Says::NoLimitsYet;
    }
    let shown = crate::limits::shown_by_window(heard, now_ms);
    if shown.is_empty() {
        return Says::Nothing;
    }
    let each = shown.into_iter().map(|(window, limit)| {
        let reserve = crate::limits::reserve_for(account, &limit);
        (window, limit.left_percent(), reserve)
    });
    Says::Limits(each.collect())
}

/// Such as `5h limit, 71% left, 7d limit, 96% left`.
pub(super) fn limits_left(limits: &[(SharedString, u8, Option<Reserve>)]) -> String {
    let each = limits.iter().map(|(window, left, reserve)| match reserve {
        Some(reserve) => format!("{window} limit, {left}% left, {}% reserved", reserve.percent()),
        None => format!("{window} limit, {left}% left"),
    });
    each.collect::<Vec<_>>().join(", ")
}

/// `None` until they have, and for accounts last used before the hub kept that, since the two can't be told apart.
pub(super) fn last_used(account: &Account, now_ms: i64, cx: &App) -> Option<String> {
    let day = look::day_ago(account.used_at_ms?, now_ms, cx)?;
    Some(format!("Last used {day}"))
}

/// `None` for a login the hub holds none of, or doesn't know the end of.
pub(super) fn ends(standing: &Standing) -> Option<&str> {
    match standing {
        Standing::Held(ends) => ends.as_deref(),
        Standing::EndingSoon(ends) | Standing::Ended(ends) => Some(ends),
        Standing::Disconnected => None,
    }
}

/// `None` for one that lasts no whole number of days.
pub(super) fn lasting(lasts_ms: i64) -> Option<String> {
    let (count, unit) = match lasts_ms {
        ..=0 => return None,
        _ if lasts_ms % YEAR_MS == 0 => (lasts_ms / YEAR_MS, "year"),
        _ if lasts_ms % DAY_MS == 0 => (lasts_ms / DAY_MS, "day"),
        _ => return None,
    };
    Some(if count == 1 { format!("a {unit}") } else { format!("{count} {unit}s") })
}

/// `None` when it describes several, or none.
fn the_one_agent(agents: &Agents) -> Option<&str> {
    let mut named = agents.named();
    let one = named.next()?;
    named.next().is_none().then_some(one.name.as_str())
}

pub(super) fn found_says(agents: &Agents) -> String {
    let whose = the_one_agent(agents).unwrap_or("Agents' CLIs");
    format!("The logins {whose} already had where agents ran. Roundhouse reads who they are, and never copies them.")
}

/// The hub learns of a login only as an agent launches under it, so there's no telling before then.
pub(super) fn none_found(agents: &Agents) -> String {
    match the_one_agent(agents) {
        Some(name) => format!("None found yet. {name}'s own login shows here once an agent has run under it."),
        None => "None found yet. An agent's own login shows here once an agent has run under it.".to_string(),
    }
}

/// What the panel says of the hub's refusal to connect a login, as a new account or, when `renewing`, in place of an
/// account's. Its message is said where it's meant for a person, as one for a name or a token it can't take is.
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
