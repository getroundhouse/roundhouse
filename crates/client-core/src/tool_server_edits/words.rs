use protocol::model::ToolServerName;

use super::edit::{Takes, Url};
use super::{Edit, Way};

pub const SIGN_IN_TO_SAVE: &str = "Your browser opens on its own page. Nothing changes until you've signed in.";

#[derive(Debug, PartialEq, Eq)]
pub enum NameConflict {
    Taken,
    Guidance(String),
    Explanation(String),
}

pub fn name_conflict<'a>(value: &str, mut names: impl Iterator<Item = &'a ToolServerName>) -> Option<NameConflict> {
    let typed = ToolServerName::typed(value).ok()?;
    let other = names.find(|name| typed.is_same_for_agents(name))?;
    if typed.as_str().eq_ignore_ascii_case(other.as_str()) {
        return Some(NameConflict::Taken);
    }
    if let Some(limit) = typed.shortened_at() {
        let why = if typed.as_str().chars().take(limit).eq(other.as_str().chars().take(limit)) {
            format!("The first {limit} characters match “{other}”. Change the start of this name.")
        } else {
            format!("Agents see the same name as “{other}”. Change the start of this name.")
        };
        return Some(NameConflict::Explanation(why));
    }
    let agents = typed.for_agents();
    let how = if agents.as_str() == other.as_str() {
        format!("Agents read this as “{other}”. Add a word to distinguish it.")
    } else {
        format!("Agents read this and “{other}” as “{}”. Add a word to distinguish it.", agents.as_str())
    };
    Some(NameConflict::Guidance(how))
}

pub fn way_says(way: Way, edit: Option<&Edit>) -> &'static str {
    if let Some(edit) = edit {
        match (edit.takes, edit.url) {
            (Takes::StayingSignedIn, _) => return "You stay signed in.",
            (Takes::SignIn, Url::Moved) => {
                return "That's another server, so you sign in to it. Nothing changes until you have.";
            }
            (Takes::SignIn, Url::SameServer) => return SIGN_IN_TO_SAVE,
            (Takes::KeyOrTheKept | Takes::WhatsTyped, _) => {}
        }
    }
    match way {
        Way::SignIn => "Your browser opens on its own page, and the hub renews the sign-in by itself.",
        Way::Key => "Sent in a header with every request, such as an API key. Only the hub keeps it.",
        Way::Neither => "For a server that anyone who can reach it can use.",
    }
}

pub fn key_says(edit: Option<&Edit>) -> &'static str {
    match edit {
        Some(edit) if edit.keeps_a_key() => "Leave it empty to keep the one you gave.",
        Some(edit) if edit.url == Url::Moved => "That's another server, so give it its key.",
        Some(_) | None => "What the server gave you.",
    }
}
