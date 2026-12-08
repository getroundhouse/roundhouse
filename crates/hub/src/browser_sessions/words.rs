use std::fmt::Write as _;

use browser::{
    Acted, Challenge, Dialog, DialogKind, Direction, Element, ElementNumber, Evaluated, Filled, Load, NotActed,
    NotOpened, Reading, Scrolled, Showing, Unnumbered,
};
use protocol::worker::BrowserAnswer;

use super::addresses::shown;
use super::summaries::Deed;

/// The most of a page's text a result holds. Claude refuses a tool's result over 25,000 tokens by default, and links'
/// addresses, which are about half of a shop's page even as [`READING`] gives them, run fewer characters to a token
/// than words, so this stays well under. It holds all of a news site's front page, and the start of a shop's search
/// results or a long article, as `docs/reference/chrome.md` measures. *Unconfirmed.*
pub(super) const TEXT_CHARS: usize = 40_000;
/// The most of `snapshot`'s list a result holds, for the same reason. It holds all of a shop's search results, and
/// the start of a long article's. *Unconfirmed.*
pub(super) const ELEMENTS_CHARS: usize = 30_000;
/// The most of what `evaluate` returned a result holds, as much as a page's text. *Unconfirmed.*
pub(super) const EVALUATED_CHARS: usize = TEXT_CHARS;
/// How a page's text gives each link's address: by its path on the page's site, and cut past 100 characters. Of the
/// pages measured in `docs/reference/chrome.md`, a shop's paths were all under 100, so what's cut there is a query.
/// Addresses were 68% and 85% of a shop's text, which this brings to 47% and 55%. A limit of 150 left them at 51% and
/// 64%. On the other pages, 100 cut at most 2% of addresses. *Unconfirmed.*
pub(super) const READING: Reading = Reading { longest_address: 100 };

/// What a page's text is, said before it.
const LINKS: &str = "The page's text, with each link as [its text](its address). An address that begins with `/` \
    is on the page's site. One that ends with `…` was cut: `snapshot` numbers the link to act on, and `evaluate` reads \
    its whole address.";

/// What's true of `snapshot`'s numbers once a page changed what it shows without loading a new document, which may
/// have kept an element or replaced it.
const IN_PLACE: &str = "`snapshot` lists what it shows now. A number it gave before acts on its element only if the \
    page kept that element.";

/// Said in place of anything of a tab whose address the browser doesn't open, such as a file of the hub's machine.
pub(super) const NOT_SHOWN: &str = "The tab shows an address the browser doesn't open, which only `http` and `https` \
    addresses are, so nothing of it is returned or done. `navigate` to an `http` or `https` address leaves it.";

pub(super) fn described(showing: &Showing) -> String {
    format!("\"{}\" at {}", showing.title, showing.address)
}

pub(super) fn not_opened(given: &str, why: &NotOpened) -> String {
    format!("Didn't open {given:?}, which {why}: the browser opens only `http` and `https` addresses.")
}

/// What an action did, by one rule for every tool that acts, with the text of a new page cut to [`TEXT_CHARS`], and the
/// summary of `deed`. A load that failed is said before the address is checked, since just after one the tab's address
/// is empty.
pub(super) fn acted(acted: &Acted, deed: &Deed) -> BrowserAnswer {
    let page = described(&acted.showing);
    let mut said = match &acted.load {
        Load::Failed(why) => {
            let failed = BrowserAnswer::failed(format!("Couldn't load the page: {why}."));
            return BrowserAnswer { summary: Some(deed.not_loaded()), ..failed };
        }
        Load::NewPage => format!("Loaded {page}."),
        Load::StillLoading => {
            format!("{page} was still loading when the call had to answer, so this is what it showed then.")
        }
        Load::SamePage => format!("The tab still shows {page}, and no new page loaded."),
        Load::Changed => format!("{page} changed in place, and no new page loaded. {IN_PLACE}"),
        Load::NewAddress => {
            format!("The page went to {page} without loading a new document, and put in what it shows. {IN_PLACE}")
        }
    };
    if !shown(&acted.showing.address) {
        return BrowserAnswer::failed(NOT_SHOWN);
    }
    match acted.challenge {
        Some(Challenge::WaitedOut) => {
            said.push_str(" A challenge, a page that checks a person is there, came first, and went.");
        }
        Some(Challenge::StillThere) => said.push_str(
            " It shows a challenge, a page that checks a person is there, which was still there when the call had to \
             answer. A snapshot in a while says whether it went.",
        ),
        None => {}
    }
    if let Some(refusal) = acted.refused {
        let status = refusal.status.map_or_else(String::new, |status| format!(", answering {status}"));
        let _ = write!(said, " The site refused this browser{status}.");
    }
    for tab in &acted.opened {
        let _ = write!(said, " The page opened tab {}, which `tabs` with `switch` acts on.", tab.0);
    }
    if let Some(dialog) = &acted.dialog {
        let _ = write!(said, " {}", dialog_open(dialog));
    }
    if let Some(text) = &acted.text {
        let (kept, left_out) = cut(text, TEXT_CHARS);
        let _ = write!(said, "\n\n{LINKS}\n\n{kept}");
        if left_out > 0 {
            let _ = write!(
                said,
                "\n\n[Left out: the last {left_out} of the text's {} characters. `evaluate` reads any part of the page, \
                 and `snapshot` with `find` finds what can be acted on.]",
                text.chars().count()
            );
        }
    }
    BrowserAnswer { summary: Some(deed.done(&acted.showing.address)), ..BrowserAnswer::said(said) }
}

/// `answer` with the summary of `deed` done on the page at `address`, unless it failed, which the hub says by one
/// rule for every tool.
pub(super) fn summed(answer: BrowserAnswer, deed: &Deed, address: &str) -> BrowserAnswer {
    if answer.failed { answer } else { BrowserAnswer { summary: Some(deed.done(address)), ..answer } }
}

/// What a dialog holding the page is, so the agent knows why the page isn't read, and how to answer it.
pub(super) fn dialog_open(dialog: &Dialog) -> String {
    let kind = match dialog.kind {
        DialogKind::Alert => "an alert",
        DialogKind::Confirm => "a confirmation",
        DialogKind::Prompt => "a prompt",
        DialogKind::BeforeUnload => "a question whether to leave the page",
    };
    format!(
        "The page has {kind} open, saying {:?}, which holds the page until `handle_dialog` answers it, so nothing \
         else can be read or done in it meanwhile.",
        dialog.message
    )
}

/// The elements as `snapshot` lists them, those whose role or name holds each word of `find` if it's given, cut to
/// [`ELEMENTS_CHARS`] in the page's order, summed up as how many it found.
pub(super) fn elements(showing: &Showing, elements: &[Element], find: Option<&str>, deed: &mut Deed) -> BrowserAnswer {
    let listed = listed(showing, elements, find);
    deed.found(find, elements.iter().filter(|element| holds(element, find)).count());
    BrowserAnswer { summary: Some(deed.done(&showing.address)), ..BrowserAnswer::said(listed) }
}

/// Whether the element's role or name holds each word of `find`.
fn holds(element: &Element, find: Option<&str>) -> bool {
    let said = format!("{} {}", element.role, element.name).to_lowercase();
    find.is_none_or(|find| find.split_whitespace().all(|word| said.contains(word.to_lowercase().as_str())))
}

fn listed(showing: &Showing, elements: &[Element], find: Option<&str>) -> String {
    let kept: Vec<&Element> = elements.iter().filter(|element| holds(element, find)).collect();
    let mut said = match find {
        Some(find) if kept.is_empty() => {
            return format!(
                "No element of {}'s {} has {find:?} in its role or name.",
                described(showing),
                elements.len()
            );
        }
        Some(find) => format!("The elements of {} with {find:?} in their role or name", described(showing)),
        None if kept.is_empty() => return format!("{} has nothing a person can act on.", described(showing)),
        None => format!("The elements of {} a person can act on", described(showing)),
    };
    said.push_str(", by number, in the page's order. A number stays its element's until the page changes.\n");
    let mut listed = 0;
    for element in &kept {
        let line = line_of(element);
        if said.len() + line.len() > ELEMENTS_CHARS {
            break;
        }
        said.push_str(&line);
        listed += 1;
    }
    if listed < kept.len() {
        let _ = write!(
            said,
            "\n[Left out: {} more elements. `snapshot` with `find` lists only those whose role or name holds the words \
             it's given.]",
            kept.len() - listed
        );
    }
    said
}

fn line_of(element: &Element) -> String {
    let mut line = format!("\n[{}] {} {:?}", element.number, element.role, element.name);
    if let Some(value) = &element.value {
        let _ = write!(line, " value={value:?}");
    }
    for state in &element.states {
        let _ = write!(line, " {state}");
    }
    if element.in_frame {
        line.push_str(" (in a frame from another site)");
    }
    line
}

/// What `evaluate`'s function came to, its value as JSON cut to [`EVALUATED_CHARS`].
pub(super) fn evaluated(evaluated: &Evaluated) -> BrowserAnswer {
    match evaluated {
        Evaluated::Value(value) => {
            let json = value.to_string();
            let (kept, left_out) = cut(&json, EVALUATED_CHARS);
            let mut said = format!("The function returned:\n\n{kept}");
            if left_out > 0 {
                let _ = write!(
                    said,
                    "\n\n[Left out: the last {left_out} of its {} characters. Return a smaller part, such as with \
                     `.slice()`.]",
                    json.chars().count()
                );
            }
            BrowserAnswer::said(said)
        }
        Evaluated::Undefined => BrowserAnswer::said("The function returned undefined."),
        Evaluated::Threw(thrown) => BrowserAnswer::failed(format!("The function threw {thrown}")),
        Evaluated::DialogOpen => BrowserAnswer::failed(
            "A dialog opened as the function ran, which holds the page until `handle_dialog` answers it, so its value \
             wasn't read.",
        ),
    }
}

/// `text` cut to at most `most` characters where a line ends, or else where a word does, in the second half of what
/// fits, with how many were left out.
pub(super) fn cut(text: &str, most: usize) -> (&str, usize) {
    let Some((end, _)) = text.char_indices().nth(most) else { return (text, 0) };
    let within = &text[..end];
    let late = |at: &usize| *at > end / 2;
    let at = within.rfind('\n').filter(late).or_else(|| within.rfind(' ').filter(late)).unwrap_or(end);
    let kept = within[..at].trim_end();
    (kept, text[kept.len()..].trim_start().chars().count())
}

/// Said when a dialog held the page as a tool ran, and had gone by the time it was to be said.
pub(super) const DIALOG_GONE: &str = "A dialog held the page as this ran, so it stopped there, and the dialog has gone \
    since. `snapshot` lists what the page shows now.";

/// What a call says when another call acting on its tab, of its chat or one switched to the tab, still held the tab as
/// its time ran out.
pub(super) fn tab_held(deed: &Deed) -> BrowserAnswer {
    let couldnt = deed.couldnt();
    BrowserAnswer::failed(format!(
        "{couldnt}: another call was still acting on the tab, which takes one call at a time, so this one did nothing."
    ))
}

/// Said when `handle_dialog` finds nothing to answer.
pub(super) const NO_DIALOG: &str = "The page has no dialog open, so there's nothing to answer.";

/// Why the element `element` numbers wasn't acted on, as a person would find it, with what gets past it.
pub(super) fn not_acted(element: ElementNumber, not: &NotActed) -> String {
    match not {
        NotActed::Unnumbered(Unnumbered::PageChanged) => format!(
            "Element {element} was numbered on a page the tab has since left or reloaded. `snapshot` numbers this \
             page's elements."
        ),
        NotActed::Unnumbered(Unnumbered::NeverGiven) => {
            format!("No snapshot of this page gave element {element}. `snapshot` numbers the page's elements.")
        }
        NotActed::Gone => format!(
            "Element {element} is no longer on the page, which removed or replaced it. `snapshot` numbers what it \
             shows now."
        ),
        NotActed::Disabled => format!("Element {element} is disabled, so it can't be acted on."),
        NotActed::Hidden => format!(
            "Element {element} isn't shown, as one in a menu that's closed isn't, so a person couldn't reach it. \
             Opening what holds it may show it."
        ),
        NotActed::Covered(over) => format!(
            "Element {element} is under {over}, which a click would reach instead, so it wasn't acted on. Closing \
             or answering what's over it may uncover it."
        ),
        NotActed::TakesNoText => format!("Element {element} isn't a field that takes text, and holds none."),
        NotActed::NotFocused => {
            format!("A click on element {element} put the focus elsewhere, so nothing was typed.")
        }
        NotActed::NoOption => format!("Element {element} is a list with no option of that label, text or value."),
        NotActed::NotTrueOrFalse => {
            format!("Element {element} is a box or a radio button, which `true` ticks and `false` clears.")
        }
        NotActed::RadioCleared => {
            format!("Element {element} is a radio button, which is cleared only by choosing another of its group.")
        }
    }
}

pub(super) fn unknown_key(key: &str) -> String {
    format!(
        "{key:?} isn't a key's name. Give a character, such as `a`, or one of Enter, Tab, Escape, Backspace, Delete, \
         ArrowUp, ArrowDown, ArrowLeft, ArrowRight, PageUp, PageDown, Home, End and Space, after any of Alt, \
         Control, Meta and Shift joined by `+`, such as `Control+a`."
    )
}

/// What `fill_form` did to each of the `given` fields, and then to the page. It failed only if no field was filled.
pub(super) fn filled(given: usize, filled: &Filled, deed: &mut Deed) -> BrowserAnswer {
    let done = filled.fields.iter().filter(|(_, outcome)| outcome.is_ok()).count();
    if done > 0 && done < given {
        deed.did_instead(format!("Filled {done} of {given} fields"));
    }
    let mut said = match (done, given) {
        (1, 1) => "Filled the field.".to_string(),
        (0, 1) => "Didn't fill the field.".to_string(),
        (0, _) => format!("Filled none of the {given} fields."),
        _ => format!("Filled {done} of the {given} fields."),
    };
    for (element, outcome) in &filled.fields {
        if let Err(not) = outcome {
            let _ = write!(said, " {}", not_acted(*element, not));
        }
    }
    match given - filled.fields.len() {
        0 => {}
        1 => said.push_str(" A dialog opened, so the last field wasn't tried."),
        untried => _ = write!(said, " A dialog opened, so the last {untried} fields weren't tried."),
    }
    let mut answer = after(&said, &filled.acted, deed);
    if done == 0 && given > 0 {
        answer = BrowserAnswer { failed: true, summary: Some(deed.couldnt()), ..answer };
    }
    answer
}

/// Which way `direction` is, and what's at its end.
pub(super) fn ends(direction: Direction) -> (&'static str, &'static str) {
    match direction {
        Direction::Up => ("up", "top"),
        Direction::Down => ("down", "bottom"),
        Direction::Left => ("left", "left edge"),
        Direction::Right => ("right", "right edge"),
    }
}

/// How far `scroll` moved, so an agent knows whether there's more, and what the page did.
pub(super) fn scrolled(direction: Direction, scrolled: &Scrolled, acted: &Acted, deed: &mut Deed) -> BrowserAnswer {
    let (way, end) = ends(direction);
    let what = if scrolled.page { "The page" } else { "The part of the page in the middle of the window" };
    let Scrolled { moved, at, shown, of, .. } = *scrolled;
    let said = if moved == 0 {
        deed.then(format!("already at the {end}"));
        format!("{what} was already at its {end}, so it didn't move.")
    } else {
        format!("{what} scrolled {way} by {moved} pixels, and shows {at} to {} of its {of}.", (at + shown).min(of))
    };
    after(&said, acted, deed)
}

/// What answering the dialog did to the page.
pub(super) fn answered(accept: bool, acted: &Acted, deed: &Deed) -> BrowserAnswer {
    after(if accept { "Accepted the dialog." } else { "Dismissed the dialog." }, acted, deed)
}

/// `first`, then what the action did, by [`acted`].
fn after(first: &str, done: &Acted, deed: &Deed) -> BrowserAnswer {
    let mut answer = acted(done, deed);
    answer.text = format!("{first} {}", answer.text);
    answer
}
