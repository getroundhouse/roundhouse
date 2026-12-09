use client_core::tool_server_edits::{Does, SIGN_IN_TO_SAVE, Way};
use client_core::tool_sign_ins::{self, NoPage};
use client_core::{ClientError, refusals};
use gpui_kit::SharedString;
use protocol::model::{ToolServerAuth, ToolServerName, ToolServerUrl, ToolSignInStatus};

use super::super::account_row::Tone;
use super::super::field::Says;
use crate::names::MACHINE;
use crate::tool_sign_in::SignInTo;

pub(super) const ABOUT: &str =
    "The tools every agent has from servers you add, signed in to, with a key or with neither.";

pub(super) const ADDED_SAYS: &str = "Every agent has these, whichever machine it's on, beside the ones its own CLI has. \
                                     This hub keeps their sign-ins.";

pub(super) const NONE_ADDED: &str = "None yet. Add one, and sign in to it once for every agent.";

pub(super) const NO_HUB: &str = "There's no hub to ask.";

pub(super) const ADD: &str = "Every agent has its tools once it's added.";

/// What running agents have of an edit, under its panel's title, whatever is changed. The chat's plug says what each
/// has once it's saved. *Unconfirmed.*
pub(super) const EDIT: &str = "Running agents have the change by their next start.";

const SIGN_IN: &str = "Your browser opens on its own page. Every agent has its tools once you've signed in.";

pub(super) const WAITING: &str = "Waiting for you to approve it in your browser.";

pub(super) const FINISHING: &str = "Finishing the sign-in.";

pub(super) const HEADER: &str = "Authorization";

pub(super) const HEADER_SAYS: &str = "Most servers want this one.";

pub(super) const KEPT: &str = "Kept";

const LOOKS_KEYED: &str = "This looks like it has a key in it. Every app on this hub can see the URL. If the server \
                           takes a key in a header, use Key.";

pub(super) fn way_called(way: Way) -> &'static str {
    match way {
        Way::SignIn => "Sign in",
        Way::Key => "Key",
        Way::Neither => "None",
    }
}

pub(super) fn way_note(way: Way) -> &'static str {
    match way {
        Way::SignIn => "In your browser",
        Way::Key => "Sent with every request",
        Way::Neither => "Anyone can use it",
    }
}

pub(super) fn edit_title(name: &ToolServerName) -> String {
    format!("Edit {name}")
}

pub(super) fn does(does: Does) -> &'static str {
    match does {
        Does::Add => "Add",
        Does::Save => "Save",
        Does::SignIn => "Sign in",
    }
}

pub(super) const TRY_AGAIN: &str = "Try again";

pub(super) fn anyway(does: &str) -> String {
    format!("{does} anyway")
}

pub(super) fn to_do(does: Does) -> &'static str {
    match does {
        Does::Add => "add it",
        Does::Save => "save it",
        Does::SignIn => "sign in",
    }
}

pub(super) fn url_says(typed: &str, there: Option<&ToolServerName>) -> Says {
    if ToolServerUrl::looks_keyed(typed) {
        return Says::Warning(LOOKS_KEYED.into());
    }
    match there {
        Some(there) => Says::Plain(format!("You've already added this one, as {there}.").into()),
        None => Says::Plain("The server's own page has it.".into()),
    }
}

pub(super) fn name_says(there: Option<&ToolServerName>) -> SharedString {
    match there {
        Some(there) => format!("So you and agents can tell it from {there}.").into(),
        None => "What you and agents call it.".into(),
    }
}

pub(super) fn sign_in_title(name: &str) -> String {
    format!("Sign in to {name}")
}

pub(super) fn sign_in(to: &SignInTo) -> &'static str {
    match to {
        SignInTo::New(_) | SignInTo::Again { .. } => SIGN_IN,
        SignInTo::Edited(_) => SIGN_IN_TO_SAVE,
    }
}

pub(super) fn starting(host: &str) -> String {
    format!("Asking {host} how you sign in to it. This can take half a minute.")
}

pub(super) fn approve_on(page: &str, to: &SignInTo) -> String {
    tool_sign_ins::approve_on(page, &to.host(), MACHINE)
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
        ToolServerAuth::SignIn { status: ToolSignInStatus::NeedsSignIn } => {
            Some(("Needs you to sign in", Tone::Problem))
        }
        // Not that it needs it, since it works for all else.
        ToolServerAuth::SignIn { status: ToolSignInStatus::NeedsMoreAccess } => {
            Some(("Sign in for more access", Tone::Problem))
        }
        // `Unknown` is a way, or a state of one, only a newer hub has, which this app has no word for.
        ToolServerAuth::SignIn { status: ToolSignInStatus::Works | ToolSignInStatus::Unknown }
        | ToolServerAuth::Neither
        | ToolServerAuth::Unknown => None,
    }
}

pub(super) fn remove_asks(name: &ToolServerName) -> String {
    format!("Remove {name}?")
}

pub(super) fn remove_says(auth: &ToolServerAuth) -> &'static str {
    match auth {
        ToolServerAuth::Key { .. } => {
            "Roundhouse forgets the server and its key, so using it again takes adding it again. The key isn't revoked \
             at the server, so it still works wherever else it's kept."
        }
        ToolServerAuth::SignIn { .. } => {
            "Roundhouse forgets the server and its sign-in, so using it again takes signing in to it again. The sign-in \
             isn't revoked at the server."
        }
        ToolServerAuth::Neither | ToolServerAuth::Unknown => {
            "Roundhouse forgets the server, so using it again takes adding it again."
        }
    }
}

pub(super) fn couldnt(what: &str, e: &ClientError) -> String {
    if e.is_not_found() {
        return refusals::gone("MCP server");
    }
    refusals::couldnt(what, e)
}
