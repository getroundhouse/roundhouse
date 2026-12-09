use std::fmt::Write as _;
use std::time::Duration;

use browser::{CommandError, Tab, TargetId};
use protocol::attachment::MediaType;
use protocol::model::{AskKey, SessionId, WorkspaceId};
use protocol::worker::{BrowserAnswer, BrowserTabId, PageImage, PageImageBytes};
use tokio::time::Instant;

use super::acting;
use super::addresses::shown;
use super::calls::BrowserCall;
use super::summaries::Deed;
use super::table::{AT_ONCE, UNUSED_FOR};
use super::words::{self, DIALOG_GONE, NOT_SHOWN, described, dialog_open, summed};
use super::{BrowserError, BrowserSessions, ChatTab, Closed};

/// How long a tool's call has once its tab is ready, waiting for another call acting on the tab included, so it answers
/// before the agent's CLI gives up on it and the agent tries again, acting twice. Claude gives an HTTP server's call 60
/// seconds, the least of the three CLIs, as their references in `docs/reference/` say, and opening a session's tab
/// takes some of that first. A first call that waits for Chrome to start, or to download, can take longer than Claude
/// waits, which nothing here bounds. Reading the tab's address, a screenshot and listing the tabs don't count against
/// this, but each has its own limit in `crates/browser`, which a browser that's stuck can add to it. *Unconfirmed.*
pub(super) const CALL_LIMIT: Duration = Duration::from_secs(40);

impl BrowserSessions {
    /// Answers a call of an agent in `chat` with what the tool says, in the chat's tab of the workspace's session, which
    /// it opens if need be. Every call goes through [`BrowserSessions::chat_tab`], so none gets past the hub's setting,
    /// and a chat whose session closed under it is told why, as the first thing it's told. A call asked again with its
    /// `key` is answered with what it did the first time.
    pub(crate) async fn use_tool(
        &self,
        workspace: &WorkspaceId,
        chat: &SessionId,
        call: BrowserCall,
        key: Option<AskKey>,
    ) -> BrowserAnswer {
        // Boxed, since every tool's future is in it, which would make every ask's answer as large.
        self.answered.once(chat, key, Box::pin(self.answer(workspace, chat, call))).await
    }

    /// Every answer has a summary: what the tool said of what it did, or else that it couldn't, or what it did.
    async fn answer(&self, workspace: &WorkspaceId, chat: &SessionId, call: BrowserCall) -> BrowserAnswer {
        let ChatTab { tab, closed_before } = match self.chat_tab(workspace, chat).await {
            Ok(chat_tab) => chat_tab,
            Err(e) => {
                let deed = Deed::of(&call, |_| None);
                return summed_up(couldnt(&deed, &e), &deed);
            }
        };
        let until = Instant::now() + CALL_LIMIT;
        // Held until the call has answered, so another acting on the tab, of this chat or one switched to it, waits for
        // it. Listing or switching tabs acts on none.
        let acting = if let BrowserCall::Tabs { .. } = call { None } else { Some(tab.acting(until).await) };
        // Named before the call acts, since a page it loads numbers its elements afresh.
        let mut deed = Deed::of(&call, |element| tab.named(element));
        let mut answer = if matches!(acting, Some(None)) {
            words::tab_held(&deed)
        } else {
            match self.used(workspace, chat, &tab, call, &mut deed, until).await {
                Ok(answer) => answer,
                Err(BrowserError::Command(CommandError::DialogOpen)) => dialog_held(&tab),
                Err(e) => couldnt(&deed, &e),
            }
        };
        if let Some(closed) = closed_before {
            answer.text = format!("{}\n\n{}", said_of(closed), answer.text);
        }
        summed_up(answer, &deed)
    }

    async fn used(
        &self,
        workspace: &WorkspaceId,
        chat: &SessionId,
        tab: &Tab,
        call: BrowserCall,
        deed: &mut Deed,
        until: Instant,
    ) -> Result<BrowserAnswer, BrowserError> {
        match call {
            BrowserCall::Navigate { to } => {
                let deed = &*deed;
                unless_dialog(tab, |tab| async move {
                    Ok(words::acted(&tab.navigate(&to, words::READING, until).await?, deed))
                })
                .await
            }
            BrowserCall::NavigateBack => in_page(tab, |tab| back(tab, deed, until)).await,
            BrowserCall::Snapshot { find } => in_page(tab, |tab| snapshot(tab, find, deed, until)).await,
            BrowserCall::Evaluate { function } => in_page(tab, |tab| evaluate(tab, function, deed, until)).await,
            BrowserCall::TakeScreenshot => in_page(tab, |tab| screenshot(tab, deed)).await,
            BrowserCall::Tabs { switch: None } => Ok(BrowserAnswer::said(self.listed(workspace, tab).await)),
            BrowserCall::Tabs { switch: Some(to) } => self.switched(workspace, chat, &to, deed).await,
            BrowserCall::Click { element } => in_page(tab, |tab| acting::click(tab, element, deed, until)).await,
            BrowserCall::Type { element, text, submit } => {
                let typing = |tab| async move { acting::type_text(tab, element, &text, submit, deed, until).await };
                in_page(tab, typing).await
            }
            BrowserCall::FillForm { fields } => {
                in_page(tab, |tab| async move { acting::fill(tab, &fields, deed, until).await }).await
            }
            BrowserCall::PressKey { key, .. } => {
                in_page(tab, |tab| async move { acting::press(tab, &key, deed, until).await }).await
            }
            BrowserCall::Scroll { direction } => in_page(tab, |tab| acting::scroll(tab, direction, deed, until)).await,
            // The one tool for a page a dialog holds.
            BrowserCall::HandleDialog { accept, prompt_text } => {
                let answering =
                    |tab| async move { acting::answer_dialog(tab, accept, prompt_text.as_deref(), deed, until).await };
                at_an_address_it_opens(tab, answering).await
            }
        }
    }

    async fn listed(&self, workspace: &WorkspaceId, chats: &Tab) -> String {
        let mut listed = String::from(
            "The workspace's tabs, in the order they opened, by ID, then title and address. This chat acts on the one \
             marked as this chat's, and `switch` with another's ID has it act on that one from now on.\n",
        );
        for tab in self.tabs(workspace) {
            // A tab that closed since it was listed isn't one to switch to.
            let Ok(showing) = tab.showing().await else { continue };
            let own = if tab == *chats { " (this chat's)" } else { "" };
            let page = if shown(&showing.address) {
                described(&showing)
            } else {
                "an address the browser doesn't open".into()
            };
            let _ = write!(listed, "\n- {}{own}: {page}", tab.target().0);
        }
        listed
    }

    async fn switched(
        &self,
        workspace: &WorkspaceId,
        chat: &SessionId,
        to: &BrowserTabId,
        deed: &Deed,
    ) -> Result<BrowserAnswer, BrowserError> {
        let tab = self.switch(workspace, chat, &TargetId(to.as_str().to_string()))?;
        let showing = tab.showing().await?;
        let (page, address) = if shown(&showing.address) {
            (described(&showing), showing.address.as_str())
        } else {
            ("an address the browser doesn't open".into(), "")
        };
        let said = format!("This chat acts on tab {} from now on, which shows {page}.", tab.target().0);
        Ok(summed(BrowserAnswer::said(said), deed, address))
    }
}

/// Why the call couldn't do what `deed` does.
fn couldnt(deed: &Deed, e: &BrowserError) -> BrowserAnswer {
    BrowserAnswer::failed(format!("{}: {e}.", deed.couldnt()))
}

fn not_shown() -> BrowserAnswer {
    BrowserAnswer::failed(NOT_SHOWN)
}

/// `answer`, with the summary of what `deed` did, or that it couldn't, where what made it didn't say.
fn summed_up(mut answer: BrowserAnswer, deed: &Deed) -> BrowserAnswer {
    let summary = answer.summary.take().unwrap_or_else(|| if answer.failed { deed.couldnt() } else { deed.done("") });
    BrowserAnswer { summary: Some(summary), ..answer }
}

/// What `using` answers of the tab's page, if the tab shows one the browser opens and no dialog holds it.
async fn in_page<'a, F>(tab: &'a Tab, using: impl FnOnce(&'a Tab) -> F) -> Result<BrowserAnswer, BrowserError>
where
    F: Future<Output = Result<BrowserAnswer, BrowserError>>,
{
    at_an_address_it_opens(tab, |tab| unless_dialog(tab, using)).await
}

/// What `using` answers of the tab's page, if the tab shows one the browser opens before it, and still does after it.
/// A failed answer stands when the tab's address is empty after, as it is just after a load fails.
async fn at_an_address_it_opens<'a, F>(
    tab: &'a Tab,
    using: impl FnOnce(&'a Tab) -> F,
) -> Result<BrowserAnswer, BrowserError>
where
    F: Future<Output = Result<BrowserAnswer, BrowserError>>,
{
    if !shown(&tab.showing().await?.address) {
        return Ok(not_shown());
    }
    let answer = using(tab).await?;
    let address = tab.showing().await?.address;
    Ok(if shown(&address) || (answer.failed && address.is_empty()) { answer } else { not_shown() })
}

/// What `using` answers, unless a dialog holds the tab's page, which is said rather than waited behind. One that opens
/// as `using` runs is `using`'s to say. A navigation goes through this alone, so it leaves a page of any address.
async fn unless_dialog<'a, F>(tab: &'a Tab, using: impl FnOnce(&'a Tab) -> F) -> Result<BrowserAnswer, BrowserError>
where
    F: Future<Output = Result<BrowserAnswer, BrowserError>>,
{
    if let Some(dialog) = tab.dialog() {
        return Ok(BrowserAnswer::failed(dialog_open(&dialog)));
    }
    using(tab).await
}

/// Back a page, if the one before is one the browser opens, which a tab that once showed a file of the hub's machine
/// could otherwise return to.
async fn back(tab: &Tab, deed: &Deed, until: Instant) -> Result<BrowserAnswer, BrowserError> {
    let Some(previous) = tab.previous(until).await? else {
        return Ok(BrowserAnswer::failed("The tab has no page before this one to go back to."));
    };
    if !shown(&previous.url) {
        return Ok(not_shown());
    }
    Ok(words::acted(&tab.go_back_to(&previous, words::READING, until).await?, deed))
}

async fn evaluate(tab: &Tab, function: String, deed: &Deed, until: Instant) -> Result<BrowserAnswer, BrowserError> {
    let evaluated = tab.evaluate(&function, until).await?;
    Ok(summed(words::evaluated(&evaluated), deed, &tab.showing().await?.address))
}

async fn snapshot(
    tab: &Tab,
    find: Option<String>,
    deed: &mut Deed,
    until: Instant,
) -> Result<BrowserAnswer, BrowserError> {
    let Some(elements) = tab.elements(until).await? else { return Ok(dialog_held(tab)) };
    Ok(words::elements(&tab.showing().await?, &elements, find.as_deref(), deed))
}

/// What fits in the tab's window, with what the tab shows, so an agent knows which page it's of.
async fn screenshot(tab: &Tab, deed: &Deed) -> Result<BrowserAnswer, BrowserError> {
    let Some(shot) = tab.screenshot().await? else { return Ok(dialog_held(tab)) };
    let showing = tab.showing().await?;
    let image = PageImage { media_type: MediaType::Png, data: PageImageBytes::new(shot.png) };
    let text = format!("The chat's tab as it shows now: {}.", described(&showing));
    let summary = Some(deed.done(&showing.address));
    Ok(BrowserAnswer { text, image: Some(image), failed: false, summary })
}

/// What a tool says when a dialog it opened, or one that opened as it ran, holds the page.
pub(super) fn dialog_held(tab: &Tab) -> BrowserAnswer {
    BrowserAnswer::failed(tab.dialog().map_or_else(|| DIALOG_GONE.to_string(), |dialog| dialog_open(&dialog)))
}

/// What a chat is told as it first acts after its session closed under it, so it doesn't carry on as if the session's
/// cookies and tabs were still there.
fn said_of(closed: Closed) -> String {
    let why = match closed {
        Closed::AtTheLimit => {
            format!("closed, since another opened with {AT_ONCE} open and this was the one used longest ago")
        }
        Closed::Unused => format!("closed, after {} minutes unused", UNUSED_FOR.as_secs() / 60),
        Closed::BrowserExited => "lost, since the hub's browser exited".to_string(),
        Closed::TurnedOff => "closed, since a person turned the hub's browser off".to_string(),
    };
    format!(
        "The workspace's browser session was {why}, so this is a new one: what the pages kept, such as sign-ins, and \
         the tabs they opened are gone, and this chat has a new tab."
    )
}
