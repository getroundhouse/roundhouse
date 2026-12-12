//! The tools that open pages, read them and choose the tab.

use protocol::worker::BrowserToolName;
use serde_json::{Value, json};

use crate::tools::definition::{Does, definition};

pub(crate) const TAKE_SCREENSHOT: &str = BrowserToolName::TakeScreenshot.name();
pub(crate) const TABS: &str = BrowserToolName::Tabs.name();
pub(crate) const NAVIGATE: &str = BrowserToolName::Navigate.name();
pub(crate) const NAVIGATE_BACK: &str = BrowserToolName::NavigateBack.name();
pub(crate) const SNAPSHOT: &str = BrowserToolName::Snapshot.name();
pub(crate) const EVALUATE: &str = BrowserToolName::Evaluate.name();

const NAVIGATE_DESCRIPTION: &str = "Opens an `http` or `https` address in this chat's tab, waits for the page to load, \
    and returns its title, address and text, with each link as [its text](its address), up to a limit. Says if the \
    site refused this browser, if a page that checks a person is there came first, if the page opened a tab or a dialog, \
    and if it was still loading when the call had to answer.";

const NAVIGATE_BACK_DESCRIPTION: &str = "Goes back a page in this chat's tab, as a browser's back button does, and says \
    what loaded, as `navigate` does.";

const SNAPSHOT_DESCRIPTION: &str = "Lists what a person can act on in the page of this chat's tab, such as links, \
    buttons and fields, those in frames from other sites included, in the page's order. Each is listed by a number, \
    with its role, its name, its value and its state, such as checked. A number stays its element's until the page \
    changes. Given `find`, it lists only those whose role or name holds each of its words.";

const EVALUATE_DESCRIPTION: &str = "Runs a JavaScript function in the page of this chat's tab, and returns what it \
    returns as JSON, awaiting a promise, or what it threw. For what the page's text leaves out, such as an attribute, \
    part of a long page, or a value of the page's scripts. A function still running when the call has to answer is \
    stopped.";

const TAKE_SCREENSHOT_DESCRIPTION: &str = "Takes a screenshot of this chat's tab, as it shows now: what fits in its \
    window, as an image, with the page's title and address.";

const TABS_DESCRIPTION: &str = "Lists this workspace's tabs, each by its ID with its page's title and address, and \
    marks the one this chat acts on. Given `switch` with a tab's ID, this chat acts on that tab from now on, such as \
    one a page opened.";

pub(super) fn definitions() -> [Value; 6] {
    [
        definition(
            NAVIGATE,
            "Open an address",
            NAVIGATE_DESCRIPTION,
            &json!({ "url": { "type": "string", "description": "The `http` or `https` address to open." } }),
            &["url"],
            Does::Moves,
        ),
        definition(NAVIGATE_BACK, "Go back", NAVIGATE_BACK_DESCRIPTION, &json!({}), &[], Does::MovesFurther),
        definition(
            SNAPSHOT,
            "List what can be acted on",
            SNAPSHOT_DESCRIPTION,
            &json!({ "find": {
                "type": "string",
                "description": "Words each listed element's role or name holds, such as `search` or `add to cart`.",
            } }),
            &[],
            Does::Reads,
        ),
        definition(
            EVALUATE,
            "Run JavaScript in the page",
            EVALUATE_DESCRIPTION,
            &json!({ "function": {
                "type": "string",
                "description": "The function's source, such as `() => document.title`, or an expression.",
            } }),
            &["function"],
            Does::Acts,
        ),
        definition(TAKE_SCREENSHOT, "Take a screenshot", TAKE_SCREENSHOT_DESCRIPTION, &json!({}), &[], Does::Reads),
        definition(
            TABS,
            "List or switch tabs",
            TABS_DESCRIPTION,
            &json!({ "switch": {
                "type": "string",
                "description": "The ID of one of the tabs, as they're listed, for this chat to act on from now on.",
            } }),
            &[],
            Does::Moves,
        ),
    ]
}
