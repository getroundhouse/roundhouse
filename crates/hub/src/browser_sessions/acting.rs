//! The tools that act on a page, each answered by what the action did, by the one rule [`words::acted`] has.

use std::time::Duration;

use browser::{ActError, AfterAction, Direction, ElementNumber, Key, Tab};
use protocol::worker::BrowserAnswer;
use tokio::time::Instant;

use super::BrowserError;
use super::summaries::Deed;
use super::tools::dialog_held;
use super::words;

/// How long an action waits for a page to begin loading before it says none did, which each action that loads nothing
/// waits all of. In `crates/browser`'s tests, a link, a form and a script that sets `location` began loading within
/// 15 ms of the click, and a script that waits or fetches first begins once that's done. A second covers a fetch a
/// site answers within it. *Unconfirmed.*
const LOAD_BEGINS: Duration = Duration::from_secs(1);

const AFTER: AfterAction = AfterAction { load_begins: LOAD_BEGINS, reading: words::READING };

pub(super) async fn click(
    tab: &Tab,
    element: ElementNumber,
    deed: &Deed,
    until: Instant,
) -> Result<BrowserAnswer, BrowserError> {
    acted_on(element, tab.click(element, AFTER, until).await.map(|acted| words::acted(&acted, deed)))
}

/// What was typed is said in the summary only once the field is known not to be a password's.
pub(super) async fn type_text(
    tab: &Tab,
    element: ElementNumber,
    text: &str,
    submit: bool,
    deed: &mut Deed,
    until: Instant,
) -> Result<BrowserAnswer, BrowserError> {
    let typed = tab.type_text(element, text, submit, AFTER, until).await.map(|typed| {
        deed.typed_into(typed.into);
        words::acted(&typed.acted, deed)
    });
    acted_on(element, typed)
}

pub(super) async fn fill(
    tab: &Tab,
    fields: &[(ElementNumber, String)],
    deed: &mut Deed,
    until: Instant,
) -> Result<BrowserAnswer, BrowserError> {
    Ok(words::filled(fields.len(), &tab.fill(fields, AFTER, until).await?, deed))
}

pub(super) async fn press(tab: &Tab, key: &Key, deed: &Deed, until: Instant) -> Result<BrowserAnswer, BrowserError> {
    Ok(words::acted(&tab.press(key, AFTER, until).await?, deed))
}

pub(super) async fn scroll(
    tab: &Tab,
    direction: Direction,
    deed: &mut Deed,
    until: Instant,
) -> Result<BrowserAnswer, BrowserError> {
    Ok(match tab.scroll(direction, AFTER, until).await? {
        Some((scrolled, acted)) => words::scrolled(direction, &scrolled, &acted, deed),
        None => dialog_held(tab),
    })
}

pub(super) async fn answer_dialog(
    tab: &Tab,
    accept: bool,
    prompt_text: Option<&str>,
    deed: &Deed,
    until: Instant,
) -> Result<BrowserAnswer, BrowserError> {
    Ok(match tab.answer_dialog(accept, prompt_text, AFTER, until).await? {
        Some(acted) => words::answered(accept, &acted, deed),
        None => BrowserAnswer::failed(words::NO_DIALOG),
    })
}

/// What the action did, or why it wasn't done to the element.
fn acted_on(element: ElementNumber, done: Result<BrowserAnswer, ActError>) -> Result<BrowserAnswer, BrowserError> {
    match done {
        Ok(answer) => Ok(answer),
        Err(ActError::Not(not)) => Ok(BrowserAnswer::failed(words::not_acted(element, &not))),
        Err(ActError::Command(e)) => Err(e.into()),
    }
}
