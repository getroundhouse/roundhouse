use client_core::tool_server_edits::Does;
use client_core::tool_sign_ins::NoPage;
use client_core::{ClientError, refusals};
use protocol::model::{ToolServerAuth, ToolSignInStatus};

use super::super::account_row::Tone;

pub(super) const ABOUT: &str = "MCP servers Tools Add server Key Sign in";

pub(super) const NO_HUB: &str = "There's no hub to ask.";
pub(super) const HEADER: &str = "Authorization";
pub(super) const KEPT: &str = "Leave blank to keep the current key";

pub(super) const LOOKS_KEYED: &str = "This looks like it has a key in it. Every app on this hub can see the URL. If the server \
                           takes a key in a header, use Key.";

pub(super) fn to_do(does: Does) -> &'static str {
    match does {
        Does::Add => "add it",
        Does::Save => "save it",
        Does::SignIn => "sign in",
    }
}

/// `to_do` is how else it may be done, such as "add".
pub(super) fn another_way(no_page: &NoPage, to_do: &str) -> String {
    let why = no_page.why();
    match no_page {
        NoPage::NoSignIn => format!("{why} To {to_do} it, choose None, or Key if it gave you one."),
        NoPage::CantSignIn(_) => format!("{why} It may take a key."),
    }
}

pub(super) fn known_by(auth: &ToolServerAuth) -> Option<(&'static str, Tone)> {
    match auth {
        ToolServerAuth::Key { .. } => Some(("Key", Tone::Plain)),
        ToolServerAuth::SignIn { status: ToolSignInStatus::CantRenew } => Some(("Can’t renew access", Tone::Problem)),
        ToolServerAuth::SignIn { status: ToolSignInStatus::NeedsSignIn } => Some(("Sign in again", Tone::Warning)),
        // Not that it needs it, since it works for all else.
        ToolServerAuth::SignIn { status: ToolSignInStatus::NeedsMoreAccess } => {
            Some(("Sign in for more access", Tone::Problem))
        }
        ToolServerAuth::Neither => Some(("None", Tone::Plain)),
        ToolServerAuth::SignIn { status: ToolSignInStatus::Works } => Some(("Signed in", Tone::Plain)),
        ToolServerAuth::SignIn { status: ToolSignInStatus::Unknown } | ToolServerAuth::Unknown => None,
    }
}

pub(super) fn remove_says(auth: &ToolServerAuth) -> &'static str {
    match auth {
        ToolServerAuth::Key { .. } => "The hub will forget this key. Servers in other projects won’t change.",
        ToolServerAuth::SignIn { .. } => "The hub will forget this sign-in. Servers in other projects won’t change.",
        ToolServerAuth::Neither | ToolServerAuth::Unknown => "Servers in other projects won’t change.",
    }
}

pub(super) fn couldnt(what: &str, e: &ClientError) -> String {
    if e.is_not_found() {
        return refusals::gone("MCP server");
    }
    refusals::couldnt(what, e)
}
