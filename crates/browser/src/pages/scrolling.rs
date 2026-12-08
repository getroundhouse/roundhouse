use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use super::arriving::{Acted, AfterAction};
use crate::client::CommandError;
use crate::contexts::{Tab, unless_dialog};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// How far the page, or the part of it that scrolled, was scrolled, so an agent knows whether there's more.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Scrolled {
    /// The window's page scrolled, rather than a part of it that scrolls apart from it, such as a list in a pane.
    pub page: bool,
    /// How far it moved, in CSS pixels, which is 0 at its end.
    pub moved: u32,
    /// Where what's shown starts, along the direction it scrolled, in CSS pixels from its start.
    pub at: u32,
    /// How much of it is shown at once.
    pub shown: u32,
    /// How long it is.
    pub of: u32,
}

/// Scrolls what's in the middle of the window, or the page, by seven eighths of what it shows, as Chrome's Page Down
/// does, so a line cut at the edge shows again. It's a script rather than the mouse's wheel, which Chrome scrolls
/// smoothly after it answers, so what's said after would be part of the way.
const SCROLLS: &str = "(along, by) => {
    const vertical = along === 'y';
    const scrolls = (element) => {
        const overflow = getComputedStyle(element)[vertical ? 'overflowY' : 'overflowX'];
        const more = vertical ? element.scrollHeight > element.clientHeight : element.scrollWidth > element.clientWidth;
        return ['auto', 'scroll', 'overlay'].includes(overflow) && more;
    };
    const page = document.scrollingElement || document.documentElement;
    let scroller = document.elementFromPoint(innerWidth / 2, innerHeight / 2);
    while (scroller && scroller !== document.body && scroller !== page && !scrolls(scroller)) {
        scroller = scroller.parentElement;
    }
    if (!scroller || scroller === document.body) scroller = page;
    const shown = vertical ? (scroller === page ? innerHeight : scroller.clientHeight)
        : (scroller === page ? innerWidth : scroller.clientWidth);
    const at = () => vertical ? scroller.scrollTop : scroller.scrollLeft;
    const from = at();
    scroller.scrollBy({ [vertical ? 'top' : 'left']: by * Math.round(shown * 7 / 8), behavior: 'instant' });
    return {
        page: scroller === page,
        moved: Math.round(Math.abs(at() - from)),
        at: Math.round(at()),
        shown: Math.round(shown),
        of: Math.round(vertical ? scroller.scrollHeight : scroller.scrollWidth),
    };
}";

impl Tab {
    /// Scrolls by about a window, and says how far, with what that did, as a page that loads more as it's scrolled
    /// changes. `None` if a dialog holds the page.
    pub async fn scroll(
        &self,
        direction: Direction,
        after: AfterAction,
        until: Instant,
    ) -> Result<Option<(Scrolled, Acted)>, CommandError> {
        const METHOD: &str = "Runtime.evaluate";
        self.following(until, async || {
            let before = self.ready_to_act(until).await?;
            let (along, by) = match direction {
                Direction::Up => ("y", -1),
                Direction::Down => ("y", 1),
                Direction::Left => ("x", -1),
                Direction::Right => ("x", 1),
            };
            let scrolling = json!({ "expression": format!("({SCROLLS})('{along}', {by})"), "returnByValue": true });
            let Some(mut said) = unless_dialog(self.send_by(METHOD, scrolling, until).await)? else {
                return Ok(None);
            };
            let scrolled = serde_json::from_value(said["result"]["value"].take())
                .map_err(|_| CommandError::Unexpected { method: METHOD.to_string() })?;
            Ok(Some((scrolled, self.after_acting(&before, after, until).await?)))
        })
        .await
    }
}
