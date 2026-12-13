use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;
use tracing::debug;

use super::going::Navigation;
use super::reading::{Read, Reading};
use crate::client::CommandError;
use crate::contexts::{ANSWERED_WITHIN, Dialog, PageState, Showing, Tab, TargetId, unless_dialog};

/// Kept back from a call's time for reading the page once waiting ends, which takes well under a second on a large
/// page.
const TO_READ: Duration = Duration::from_secs(2);
/// How long a page that has loaded is given for its network to go quiet, as one that draws its content with scripts
/// after it loads does. A page that keeps polling never does.
const SETTLING: Duration = Duration::from_secs(3);
/// How often a challenge's page is read again while it waits, beside each new page it loads.
const LOOKING_AGAIN: Duration = Duration::from_secs(1);
/// How long a page that changed in place goes with no request beginning or ending before its network counts as quiet,
/// as long as Chrome's `networkAlmostIdle` waits. A page that changes in place says no lifecycle event, so this is
/// counted from `Network`'s events instead. *Unconfirmed.*
const QUIET_FOR: Duration = Duration::from_millis(500);

/// How what an action did is found out, which the caller decides, since it decides how long a call takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AfterAction {
    /// How long to wait for a page to begin loading, a tab to open or a request to begin, before saying none did.
    /// Each action that does none waits it all, and no longer.
    pub load_begins: Duration,
    /// How a page that loads is read.
    pub reading: Reading,
}

/// What an action did, as every tool that acts on a page says it: the page the tab shows after, whether a new one
/// loaded, its text if so, and anything in the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Acted {
    pub showing: Showing,
    pub load: Load,
    /// Open as the call ended, holding the page until it's answered, so the page wasn't read.
    pub dialog: Option<Dialog>,
    pub challenge: Option<Challenge>,
    pub refused: Option<Refusal>,
    /// The page's text, as a person reads it with each link's address, when a new page loaded and no dialog holds it.
    pub text: Option<String>,
    /// The tabs a page opened during the action, which the agent can switch to.
    pub opened: Vec<TargetId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Load {
    /// A new page loaded.
    NewPage,
    /// A new page started loading, and hadn't finished when the call had to answer.
    StillLoading,
    /// The tab still shows the page it showed.
    SamePage,
    /// The tab still shows the page it showed, whose text the action changed, or only the part of its address after
    /// `#`.
    Changed,
    /// The page went to another address without loading a new document, as one that draws its next results itself
    /// does, and its text was read once its network was quiet.
    NewAddress,
    /// The browser couldn't load the page, for the reason Chrome gives, such as `net::ERR_NAME_NOT_RESOLVED`.
    Failed(String),
}

/// A page that checks a person is there, such as Cloudflare's "Just a moment", which holds still while it works, so a
/// page that stopped changing hasn't passed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Challenge {
    /// It went, and the page behind it loaded.
    WaitedOut,
    /// It was still there when the call had to answer.
    StillThere,
}

/// The page says this browser was refused, or the site answered with a status that refuses, such as 403 or 429.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// `None` where Chrome doesn't say.
    pub status: Option<u16>,
}

/// Statuses a site refuses a browser with, rather than says a page isn't there.
const REFUSING: [u16; 3] = [401, 403, 429];

/// What a tab was at as an action began, to tell what the action changed.
pub(crate) struct Before {
    at: Mark,
    when: Instant,
    tabs: Vec<TargetId>,
    /// What the tab showed, as Chrome says it, which a dialog doesn't hold.
    showing: Showing,
    /// What [`SAYS_WHETHER_IT_CHANGED`] came to, unless a dialog held the page.
    page: Option<Value>,
}

/// Where a tab's page was in its loads, the tabs it opened and its requests, so a wait can tell a new one.
#[derive(Clone, Copy)]
struct Mark {
    document: u64,
    loads: u64,
    opened: u64,
    network: u64,
}

impl Mark {
    fn of(state: &PageState) -> Self {
        Self { document: state.document, loads: state.loads, opened: state.opened, network: state.network }
    }

    fn loading_began(self, state: &PageState) -> bool {
        state.document != self.document || state.loads != self.loads
    }
}

/// What changes when a page shows something else in place: its address, how much text it has, or how many elements.
/// A box ticked changes none of them, so a page this comes to the same for may still have changed.
const SAYS_WHETHER_IT_CHANGED: &str = "[location.href, document.documentElement ? \
    document.documentElement.textContent.length : 0, document.getElementsByTagName('*').length]";

impl Tab {
    /// Runs `act`, which moves the tab's page, with the page's requests followed, so what it began can be waited out,
    /// and stops following them however `act` ends. Requests begun before are forgotten, as nothing says when they
    /// end. Chrome answers neither `Network.enable` nor `Network.disable` while a dialog holds the page, so one left
    /// open goes on being followed, which lets answering a dialog an action opened follow what the answer begins.
    pub(crate) async fn following<T, E: From<CommandError>>(
        &self,
        until: Instant,
        act: impl AsyncFnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        self.forget_requests();
        unless_dialog(self.send_by("Network.enable", json!({}), until).await)?;
        let done = act().await;
        // Not by `until`, which may have passed.
        let stopping = self.send_by("Network.disable", json!({}), Instant::now() + ANSWERED_WITHIN).await;
        if let Err(error) = unless_dialog(stopping) {
            debug!(name: "browser.requests.still_followed", %error, "Couldn't stop following the tab's requests");
        }
        done
    }

    /// Where the tab was before something moved its page.
    pub(crate) async fn before(&self) -> Result<Before, CommandError> {
        let at = Mark::of(&self.page().borrow());
        let tabs = self.beside().iter().map(|tab| tab.target().clone()).collect();
        let showing = self.showing().await?;
        Ok(Before { at, when: Instant::now(), tabs, showing, page: None })
    }

    /// What the tab was at before an action, once it's in front of any tab its page opened, as a person brings it to
    /// act on it. Chrome holds a mouse's moves in a tab behind another, as `docs/reference/chrome.md` says.
    pub(crate) async fn ready_to_act(&self, until: Instant) -> Result<Before, CommandError> {
        self.send("Page.bringToFront", json!({}), until.saturating_duration_since(Instant::now())).await?;
        let mut before = self.before().await?;
        let reading = json!({ "expression": SAYS_WHETHER_IT_CHANGED, "returnByValue": true });
        let read = unless_dialog(self.send_by("Runtime.evaluate", reading, until).await)?;
        before.page = read.map(|mut read| read["result"]["value"].take());
        Ok(before)
    }

    /// What an action did, once a page it began loading has loaded, or once [`AfterAction::load_begins`] has passed
    /// with none begun, by `until`. A tab the page opens ends the wait too, as soon as it's listed, so it's said
    /// however long it took to open within the wait. One a page opens later, as after a timer, isn't said, and `tabs`
    /// lists it then. A page that began nothing in all of the wait, a request included, has nothing to wait out, so
    /// it's said as it is then.
    pub(crate) async fn after_acting(
        &self,
        before: &Before,
        after: AfterAction,
        until: Instant,
    ) -> Result<Acted, CommandError> {
        let mut page = self.page();
        let at = before.at;
        let began = |state: &PageState| state.dialog.is_some() || at.loading_began(state) || state.opened != at.opened;
        let read_by = until.checked_sub(TO_READ).unwrap_or(until).max(Instant::now());
        let began = waited(&mut page, (Instant::now() + after.load_begins).min(read_by), began).await;
        let asked_nothing = |state: &PageState| state.requests.is_empty() && state.network == at.network;
        if !began && asked_nothing(&page.borrow()) {
            return self.as_it_is(before, after.reading, until).await;
        }
        let loading = at.loading_began(&page.borrow());
        let load =
            if loading { loaded(&mut page, at, Navigation::MayStayInPlace, read_by).await } else { Load::SamePage };
        self.ended(before, load, after.reading, until).await
    }

    /// What moving the page did, once it ended as `load` says, by the one rule for every tool that can move it.
    async fn ended(
        &self,
        before: &Before,
        load: Load,
        reading: Reading,
        until: Instant,
    ) -> Result<Acted, CommandError> {
        if load == Load::SamePage {
            let read_by = until.checked_sub(TO_READ).unwrap_or(until).max(Instant::now());
            self.in_place(before, reading, read_by, until).await
        } else {
            self.arrived(before, load, reading, until).await
        }
    }

    /// What moving the page did when it loaded no new document, once the page's network is quiet, by `read_by`: the
    /// page may have gone to another address and put in what it shows there, changed in place, or stayed as it was.
    async fn in_place(
        &self,
        before: &Before,
        reading: Reading,
        read_by: Instant,
        until: Instant,
    ) -> Result<Acted, CommandError> {
        self.network_quiet(before, (Instant::now() + SETTLING).min(read_by)).await;
        self.as_it_is(before, reading, until).await
    }

    /// What a page whose action began no load in the wait for one shows against what it showed before: another
    /// address, with what it put in there, or a new page a script went to after that wait, a change in place, or the
    /// same page.
    async fn as_it_is(&self, before: &Before, reading: Reading, until: Instant) -> Result<Acted, CommandError> {
        let showing = self.showing().await?;
        if without_fragment(&showing.address) != without_fragment(&before.showing.address) {
            let state = self.page().borrow().clone();
            let load = if state.document == before.at.document {
                Load::NewAddress
            } else if state.loading {
                Load::StillLoading
            } else {
                Load::NewPage
            };
            return self.arrived(before, load, reading, until).await;
        }
        let changed = showing != before.showing || self.changed_in_place(before, until).await?;
        self.acted(before, if changed { Load::Changed } else { Load::SamePage }, None, None).await
    }

    /// Whether what [`SAYS_WHETHER_IT_CHANGED`] comes to now differs from before the action, which only an action
    /// that reads it first can tell.
    async fn changed_in_place(&self, before: &Before, until: Instant) -> Result<bool, CommandError> {
        let Some(was) = &before.page else { return Ok(false) };
        let reading = json!({ "expression": SAYS_WHETHER_IT_CHANGED, "returnByValue": true });
        let read = unless_dialog(self.send_by("Runtime.evaluate", reading, until).await)?;
        Ok(read.is_some_and(|mut read| *was != read["result"]["value"].take()))
    }

    /// Waits until no request is open, of those begun since [`Tab::following`] began, and none has begun or ended for
    /// [`QUIET_FOR`], counted from the action's start, by `until`. A dialog ends it. So an action that began none in a
    /// wait as long as [`QUIET_FOR`] waits no more.
    async fn network_quiet(&self, before: &Before, until: Instant) {
        let mut page = self.page();
        let (mut seen, mut since) = (before.at.network, before.when);
        loop {
            if !waited(&mut page, until, |state| state.dialog.is_some() || state.requests.is_empty()).await {
                return;
            }
            let network = {
                let state = page.borrow();
                if state.dialog.is_some() {
                    return;
                }
                state.network
            };
            if network != seen {
                (seen, since) = (network, Instant::now());
            }
            let quiet_at = since + QUIET_FOR;
            if Instant::now() >= quiet_at
                || !waited(&mut page, quiet_at.min(until), |state| state.dialog.is_some() || state.network != seen)
                    .await
                || page.borrow().dialog.is_some()
            {
                return;
            }
        }
    }

    /// Waits for the new page an action loads, and for any challenge on it to go, and says what it did, by `until`.
    pub(super) async fn arrival(
        &self,
        before: &Before,
        navigation: Navigation,
        reading: Reading,
        until: Instant,
    ) -> Result<Acted, CommandError> {
        let read_by = until.checked_sub(TO_READ).unwrap_or(until).max(Instant::now());
        let load = loaded(&mut self.page(), before.at, navigation, read_by).await;
        self.ended(before, load, reading, until).await
    }

    /// Reads the page the tab arrived at, waiting for any challenge on it to go, and says what the action did, by
    /// `until`.
    async fn arrived(
        &self,
        before: &Before,
        mut load: Load,
        reading: Reading,
        until: Instant,
    ) -> Result<Acted, CommandError> {
        let read_by = until.checked_sub(TO_READ).unwrap_or(until).max(Instant::now());
        let mut page = self.page();
        let mut challenge = None;
        let read = loop {
            // The navigation event can arrive on either side of the answer to this read.
            let at = Mark::of(&page.borrow());
            let changed = |state: &PageState| state.dialog.is_some() || state.document != at.document;
            match self.read(reading, until).await {
                Err(error) if error.navigated_or_closed() => {
                    if !waited(&mut page, read_by, changed).await
                        || page.borrow().document == at.document
                        || Instant::now() >= until
                    {
                        return Err(error);
                    }
                }
                Err(error) => return Err(error),
                Ok(Some(read)) if read.challenge => {
                    if challenge.is_some() && Instant::now() >= read_by {
                        break Some(read);
                    }
                    challenge = Some(Challenge::StillThere);
                    let looking = Instant::now() + LOOKING_AGAIN;
                    if !waited(&mut page, looking.min(read_by), changed).await {
                        continue;
                    }
                }
                Ok(read) => {
                    if challenge.is_some() && read.is_some() {
                        challenge = Some(Challenge::WaitedOut);
                    }
                    break read;
                }
            }
            load = loaded(&mut page, at, Navigation::NewDocument, read_by).await;
        };
        self.acted(before, load, read, challenge).await
    }

    pub(crate) async fn acted(
        &self,
        before: &Before,
        load: Load,
        read: Option<Read>,
        challenge: Option<Challenge>,
    ) -> Result<Acted, CommandError> {
        let showing = self.showing().await?;
        let dialog = self.dialog();
        let new = matches!(load, Load::NewPage | Load::StillLoading | Load::NewAddress);
        let refused = read.as_ref().and_then(|read| {
            let status = (read.status != 0).then_some(read.status);
            let refuses = read.refused || status.is_some_and(|status| REFUSING.contains(&status));
            (refuses && challenge != Some(Challenge::StillThere)).then_some(Refusal { status })
        });
        let text = read.filter(|_| new).map(|read| read.text);
        let opened = self.beside().into_iter().map(|tab| tab.target().clone());
        let opened = opened.filter(|tab| !before.tabs.contains(tab)).collect();
        Ok(Acted { showing, load, dialog, challenge, refused, text, opened })
    }
}

/// Whether a page began loading after `at` and finished by `until`, and then waits for its network to go quiet, for a
/// while. A load that stops on the same document, as going to a fragment of the page or a link answered with 204
/// does, ends the wait. A dialog ends both waits, since it holds the page.
async fn loaded(page: &mut watch::Receiver<PageState>, at: Mark, navigation: Navigation, until: Instant) -> Load {
    let done = |state: &PageState| {
        let stopped_in_place =
            navigation == Navigation::MayStayInPlace && state.loads != at.loads && !state.going_through_history;
        state.dialog.is_some() || (!state.loading && (state.document != at.document || stopped_in_place))
    };
    if !waited(page, until, done).await {
        return if navigation == Navigation::NewDocument || page.borrow().document != at.document {
            Load::StillLoading
        } else {
            Load::SamePage
        };
    }
    if page.borrow().document == at.document {
        return Load::SamePage;
    }
    let quiet = |state: &PageState| state.dialog.is_some() || state.quiet;
    waited(page, (Instant::now() + SETTLING).min(until), quiet).await;
    Load::NewPage
}

/// Whether the page's state came to hold `holds` by `until`.
pub(super) async fn waited(
    page: &mut watch::Receiver<PageState>,
    until: Instant,
    holds: impl FnMut(&PageState) -> bool,
) -> bool {
    matches!(tokio::time::timeout_at(until, page.wait_for(holds)).await, Ok(Ok(_)))
}

/// An address as a page's location gives it, up to any `#`, which names a part of the same page.
fn without_fragment(address: &str) -> &str {
    address.split_once('#').map_or(address, |(before, _)| before)
}
