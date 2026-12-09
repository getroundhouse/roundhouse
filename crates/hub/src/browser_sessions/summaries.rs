//! What a call did, in one short sentence a chat shows as the call's line, by one rule for every tool: what was done,
//! naming the element it was done to, then the site of the page the tab showed after. The input of a call that acts
//! on an element has only its number, so only the hub can say this. *Unconfirmed:* the words.

use browser::{ElementNumber, Named, TextField};
use protocol::model::web_site;

use super::calls::BrowserCall;
use super::words::{cut, ends};

/// The most of an element's name, or of what was typed, that a summary holds, so a line has room for the site.
/// *Unconfirmed.*
const PART_CHARS: usize = 60;
/// Past this many, a form's fields are counted rather than named.
const NAMED_FIELDS: usize = 3;

/// What a call does, as its summary says it.
pub(super) struct Deed {
    /// Such as "click Next page", after "Couldn't".
    doing: String,
    /// Such as "Clicked Next page", before where.
    did: String,
    /// For `type`, `did` with what was typed, which is said only once the field is known not to be a password's.
    did_with_text: Option<String>,
    site: Site,
    /// Said after the site, such as that a scroll was already at the end.
    then: Option<String>,
    /// Loading a page is what it's for, so a load that failed is the deed failing.
    loads: bool,
}

/// Where the site of the page goes in a summary.
#[derive(Clone, Copy)]
enum Site {
    /// After what was done, and this, such as " on ".
    After(&'static str),
    /// As what was done to, as in "Opened amazon.com".
    DoneTo,
    /// Nowhere, as listing the tabs is of no page.
    Unsaid,
}

impl Deed {
    fn new(doing: String, did: String, site: Site) -> Self {
        Self { doing, did, did_with_text: None, site, then: None, loads: false }
    }

    /// What `call` does, with each element it acts on by what `named` says it's called.
    pub(super) fn of(call: &BrowserCall, named: impl Fn(ElementNumber) -> Option<Named>) -> Self {
        let element = |number| element(named(number));
        let (doing, did) = match call {
            BrowserCall::Navigate { to } => return Self::opening(to.as_str()),
            BrowserCall::NavigateBack => {
                return Self { loads: true, ..Self::new("go back".into(), "Went back".into(), Site::After(" to ")) };
            }
            BrowserCall::Tabs { switch: None } => {
                return Self::new("list the tabs".into(), "Listed the tabs".into(), Site::Unsaid);
            }
            BrowserCall::Type { element: number, text, submit } => {
                return Self::typing(&element(*number), text, *submit);
            }
            BrowserCall::PressKey { given, .. } => return Self::pressing(given),
            BrowserCall::TakeScreenshot => {
                return Self::new("take a screenshot".into(), "Took a screenshot".into(), Site::After(" of "));
            }
            BrowserCall::Tabs { switch: Some(_) } => ("switch tabs".into(), "Switched to a tab".into()),
            BrowserCall::Snapshot { find: None } => {
                ("list what can be acted on".into(), "Listed what can be acted on".into())
            }
            BrowserCall::Snapshot { find: Some(find) } => {
                (format!("look for {}", quoted(find)), format!("Looked for {}", quoted(find)))
            }
            BrowserCall::Evaluate { .. } => ("run JavaScript".into(), "Ran JavaScript".into()),
            BrowserCall::Click { element: number } => {
                let element = element(*number);
                (format!("click {element}"), format!("Clicked {element}"))
            }
            BrowserCall::FillForm { fields } => {
                let fields = named_fields(fields.iter().map(|(number, _)| element(*number)).collect());
                (format!("fill {fields}"), format!("Filled {fields}"))
            }
            BrowserCall::Scroll { direction } => {
                let (way, _) = ends(*direction);
                (format!("scroll {way}"), format!("Scrolled {way}"))
            }
            BrowserCall::HandleDialog { accept: true, .. } => {
                ("accept the dialog".into(), "Accepted the dialog".into())
            }
            BrowserCall::HandleDialog { accept: false, .. } => {
                ("dismiss the dialog".into(), "Dismissed the dialog".into())
            }
        };
        Self::new(doing, did, Site::After(" on "))
    }

    /// Opening `given`, which may not be an address at all.
    pub(super) fn opening(given: &str) -> Self {
        let site = web_site(given).map_or_else(|| "the address".to_string(), part);
        let opened = Self::new(format!("open {site}"), "Opened".into(), Site::DoneTo);
        Self { loads: true, ..opened }
    }

    /// Pressing the key `given` names, which may not be one.
    pub(super) fn pressing(given: &str) -> Self {
        let key = part(given);
        Self::new(format!("press {key}"), format!("Pressed {key}"), Site::After(" on "))
    }

    fn typing(element: &str, text: &str, submit: bool) -> Self {
        let then = if submit { " and pressed Enter" } else { "" };
        let did = format!("Typed into {element}{then}");
        let with_text = format!("Typed {} into {element}{then}", part(text));
        let typing = Self::new(format!("type into {element}"), did, Site::After(" on "));
        Self { did_with_text: Some(with_text), ..typing }
    }

    /// What was typed is said from now on, unless it went into a password's field.
    pub(super) fn typed_into(&mut self, field: TextField) {
        match field {
            TextField::Text => self.did = self.did_with_text.take().unwrap_or_else(|| self.did.clone()),
            TextField::Password => self.did_with_text = None,
        }
    }

    /// Says what was done as `did`, such as how many of a form's fields were filled.
    pub(super) fn did_instead(&mut self, did: String) {
        self.did = did;
    }

    /// Says `then` after the site.
    pub(super) fn then(&mut self, then: String) {
        self.then = Some(then);
    }

    /// Says how many elements `snapshot` listed, or found with `find`'s words.
    pub(super) fn found(&mut self, find: Option<&str>, found: usize) {
        let elements = if found == 1 { "1 element".to_string() } else { format!("{found} elements") };
        self.did = match (find, found) {
            (Some(find), 0) => format!("Found nothing matching {}", quoted(find)),
            (Some(find), _) => format!("Found {elements} matching {}", quoted(find)),
            (None, _) => format!("Listed {elements}"),
        };
    }

    /// What was done, on the page at `address`.
    pub(super) fn done(&self, address: &str) -> String {
        let mut done = match (self.site, web_site(address)) {
            (Site::After(at), Some(site)) => format!("{}{at}{site}", self.did),
            (Site::DoneTo, Some(site)) => format!("{} {site}", self.did),
            (Site::DoneTo, None) => format!("{} the page", self.did),
            (Site::After(_), None) | (Site::Unsaid, _) => self.did.clone(),
        };
        if let Some(then) = &self.then {
            done = format!("{done}, {then}");
        }
        done
    }

    /// Why it wasn't done is said in the result.
    pub(super) fn couldnt(&self) -> String {
        format!("Couldn't {}", self.doing)
    }

    /// Done, but the page it led to didn't load, which for one whose deed is to load a page is the deed failing.
    pub(super) fn not_loaded(&self) -> String {
        if self.loads { self.couldnt() } else { format!("{}, and the page didn't load", self.did) }
    }
}

/// An element by its name, or else its role, as the last snapshot listed it.
fn element(named: Option<Named>) -> String {
    match named {
        Some(Named { name, .. }) if !name.trim().is_empty() => part(&name),
        Some(Named { role, .. }) => {
            let role = role.to_lowercase();
            let article = if role.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
            format!("{article} {role}")
        }
        None => "an element".to_string(),
    }
}

/// A form's fields by their names, or how many there are.
fn named_fields(mut names: Vec<String>) -> String {
    match names.len() {
        0 => "no fields".to_string(),
        1 => names.remove(0),
        count if count > NAMED_FIELDS => format!("{count} fields"),
        _ => {
            let last = names.pop().unwrap_or_default();
            format!("{} and {last}", names.join(", "))
        }
    }
}

/// Its first line with anything on it, cut to [`PART_CHARS`].
fn part(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    let (kept, left_out) = cut(line, PART_CHARS);
    if left_out > 0 { format!("{kept}…") } else { kept.to_string() }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", part(text))
}
