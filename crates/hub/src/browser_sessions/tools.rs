use std::fmt::Write as _;

use browser::{Showing, Tab, TargetId};
use protocol::attachment::MediaType;
use protocol::model::{SessionId, WorkspaceId};
use protocol::worker::{BrowserAnswer, BrowserTabId, PageImage, PageImageBytes};

use super::table::{AT_ONCE, UNUSED_FOR};
use super::{BrowserError, BrowserSessions, ChatTab, Closed};

/// The browser's tools, by what each does, as [`protocol::worker::BrowserTool`] names them, but for one a hub doesn't
/// know, which it refuses before this.
pub(crate) enum BrowserCall {
    TakeScreenshot,
    Tabs { switch: Option<BrowserTabId> },
}

impl BrowserSessions {
    /// Answers a call of an agent in `chat` with what the tool says, in the chat's tab of the workspace's session, which
    /// it opens if need be. Every call goes through [`BrowserSessions::chat_tab`], so none gets past the hub's setting,
    /// and a chat whose session closed under it is told why, as the first thing it's told.
    pub(crate) async fn use_tool(&self, workspace: &WorkspaceId, chat: &SessionId, call: BrowserCall) -> BrowserAnswer {
        let doing = call.doing();
        let couldnt = |e: BrowserError| BrowserAnswer::failed(format!("Couldn't {doing}: {e}."));
        let ChatTab { tab, closed_before } = match self.chat_tab(workspace, chat).await {
            Ok(chat_tab) => chat_tab,
            Err(e) => return couldnt(e),
        };
        let mut answer = match call {
            BrowserCall::TakeScreenshot => screenshot(&tab).await,
            BrowserCall::Tabs { switch: None } => Ok(BrowserAnswer::said(self.listed(workspace, &tab).await)),
            BrowserCall::Tabs { switch: Some(to) } => self.switched(workspace, chat, &to).await,
        }
        .unwrap_or_else(couldnt);
        if let Some(closed) = closed_before {
            answer.text = format!("{}\n\n{}", said_of(closed), answer.text);
        }
        answer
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
            let _ = write!(listed, "\n- {}{own}: {}", tab.target().0, described(&showing));
        }
        listed
    }

    async fn switched(
        &self,
        workspace: &WorkspaceId,
        chat: &SessionId,
        to: &BrowserTabId,
    ) -> Result<BrowserAnswer, BrowserError> {
        let tab = self.switch(workspace, chat, &TargetId(to.as_str().to_string()))?;
        let showing = tab.showing().await?;
        Ok(BrowserAnswer::said(format!(
            "This chat acts on tab {} from now on, which shows {}.",
            tab.target().0,
            described(&showing)
        )))
    }
}

/// What fits in the tab's window, with what the tab shows, so an agent knows which page it's of.
async fn screenshot(tab: &Tab) -> Result<BrowserAnswer, BrowserError> {
    let png = tab.screenshot().await?.png;
    let showing = tab.showing().await?;
    let image = PageImage { media_type: MediaType::Png, data: PageImageBytes::new(png) };
    let text = format!("The chat's tab as it shows now: {}.", described(&showing));
    Ok(BrowserAnswer { text, image: Some(image), failed: false })
}

fn described(showing: &Showing) -> String {
    format!("\"{}\" at {}", showing.title, showing.address)
}

impl BrowserCall {
    fn doing(&self) -> &'static str {
        match self {
            Self::TakeScreenshot => "take a screenshot",
            Self::Tabs { switch: None } => "list the tabs",
            Self::Tabs { switch: Some(_) } => "switch tabs",
        }
    }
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
