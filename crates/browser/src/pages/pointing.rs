use serde_json::{Value, json};
use tokio::time::Instant;

use super::acting::{ActError, NotActed};
use super::elements::Found;
use crate::client::CommandError;
use crate::contexts::Tab;

/// Whether a person could act on the element: it isn't disabled, and it's shown.
const STATE: &str = "function() {
    if (this.nodeType !== Node.ELEMENT_NODE) return 'shown';
    if (this.matches(':disabled') || this.getAttribute('aria-disabled') === 'true') return 'disabled';
    return this.checkVisibility({ visibilityProperty: true }) ? 'shown' : 'hidden';
}";

/// What a node is, as its tag and the start of its text, to say what covers an element.
const DESCRIBE: &str = "(node) => {
    const element = node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement;
    if (!element) return 'another page';
    const text = (element.innerText || '').trim().replace(/\\s+/g, ' ');
    return element.localName + (text ? ` \"${text.length > 60 ? text.slice(0, 60) + '…' : text}\"` : '');
}";

/// `null` if `hit`, the node at a point, is the element, is inside it, or is in one of its labels, which a click
/// reaches it through, as on a box to tick whose label is drawn over it. Otherwise what `hit` is.
fn on_it() -> String {
    format!(
        "function(hit) {{
            for (let at = hit; at; at = at.parentNode || at.host) {{ if (at === this) return null; }}
            if (this.labels && [...this.labels].some((label) => label.contains(hit))) return null;
            return ({DESCRIBE})(hit);
        }}"
    )
}

impl Tab {
    /// A point in the tab's window, in CSS pixels, where the element is the top thing once it's scrolled into view, so
    /// a click there reaches it rather than what's over it. The middle of each of its boxes is tried in turn, as a link
    /// that wraps has one for each line. An element in a frame from another site is placed by where the frame's
    /// content starts in the page.
    pub async fn point_at(&self, found: &Found, until: Instant) -> Result<(f64, f64), ActError> {
        match self.call_on(found, STATE, until).await?.as_str() {
            Some("disabled") => return Err(NotActed::Disabled.into()),
            Some("hidden") => return Err(NotActed::Hidden.into()),
            _ => {}
        }
        let client = self.client()?;
        let limit = || until.saturating_duration_since(Instant::now());
        let node = json!({ "backendNodeId": found.node.backend.0 });
        let session = Some(&found.session);
        // Chrome refuses both for an element with no box, as one whose part of the page isn't laid out has.
        let scrolled = client.send("DOM.scrollIntoViewIfNeeded", node.clone(), session, limit()).await;
        let quads = match scrolled.and(client.send("DOM.getContentQuads", node, session, limit()).await) {
            Ok(quads) => quads,
            Err(CommandError::Refused { .. }) => return Err(NotActed::Hidden.into()),
            Err(e) => return Err(e.into()),
        };
        let metrics = client.send("Page.getLayoutMetrics", json!({}), session, limit()).await?;
        let window = &metrics["cssVisualViewport"];
        let size = |along: &str| window[along].as_f64().unwrap_or(0.0);
        let mut covered = None;
        for quad in quads["quads"].as_array().map_or_default(Vec::as_slice) {
            let Some((x, y)) = middle(quad, (size("clientWidth"), size("clientHeight"))) else { continue };
            // In the page, rather than the window, as Chrome takes it.
            let in_page = (pixel(f64::from(x) + size("pageX")), pixel(f64::from(y) + size("pageY")));
            match self.over(found, in_page, until).await? {
                None => {
                    let (left, top) = self.frame_offset(found, until).await?;
                    return Ok((f64::from(x) + left, f64::from(y) + top));
                }
                Some(over) => _ = covered.get_or_insert(over),
            }
        }
        Err(covered.map_or(NotActed::Hidden, NotActed::Covered).into())
    }

    /// What's over the element at `at`, in its frame's page rather than its window, since `DOM.getNodeForLocation`
    /// takes that, and finds only what's shown. `None` if nothing is.
    async fn over(&self, found: &Found, (x, y): (i32, i32), until: Instant) -> Result<Option<String>, CommandError> {
        let client = self.client()?;
        let limit = || until.saturating_duration_since(Instant::now());
        let session = Some(&found.session);
        let locating = json!({ "x": x, "y": y });
        let Ok(hit) = client.send("DOM.getNodeForLocation", locating, session, limit()).await else {
            return Ok(Some("the edge of the window".to_string()));
        };
        let resolving = json!({ "backendNodeId": hit["backendNodeId"] });
        let mut resolved = client.send("DOM.resolveNode", resolving, session, limit()).await?;
        let hit = resolved["object"]["objectId"].take();
        let asking = json!({
            "objectId": found.object,
            "functionDeclaration": on_it(),
            "arguments": [{ "objectId": hit }],
            "returnByValue": true,
        });
        let said = match client.send("Runtime.callFunctionOn", asking, session, limit()).await {
            Ok(mut said) => said["result"]["value"].take(),
            // What's over it is in another frame of the page's, which a function on the element can't be given.
            Err(CommandError::Refused { .. }) => {
                let describing = json!({ "objectId": hit, "functionDeclaration": format!("function() {{ return ({DESCRIBE})(this) }}"), "returnByValue": true });
                client.send("Runtime.callFunctionOn", describing, session, limit()).await?["result"]["value"].take()
            }
            Err(e) => return Err(e),
        };
        Ok(said.as_str().map(str::to_string))
    }

    /// Where the content of the frame from another site that holds the element starts in the tab, or nothing for an
    /// element in the tab's page, which Chrome places in the tab already, those in frames from its site included.
    async fn frame_offset(&self, found: &Found, until: Instant) -> Result<(f64, f64), CommandError> {
        let Some(frame) = &found.node.frame else { return Ok((0.0, 0.0)) };
        let client = self.client()?;
        let limit = || until.saturating_duration_since(Instant::now());
        let owner =
            client.send("DOM.getFrameOwner", json!({ "frameId": frame }), Some(self.session()), limit()).await?;
        let owner = json!({ "backendNodeId": owner["backendNodeId"] });
        let said = client.send("DOM.getBoxModel", owner, Some(self.session()), limit()).await?;
        let corners: Option<Vec<f64>> =
            said["model"]["content"].as_array().map(|at| at.iter().filter_map(Value::as_f64).collect());
        match corners.as_deref() {
            Some([left, top, ..]) => Ok((*left, *top)),
            _ => Err(CommandError::Unexpected { method: "DOM.getBoxModel".to_string() }),
        }
    }
}

/// The middle of the part of `quad`, four corners clockwise from the top left, that's in a window `width` by
/// `height`, in whole pixels, since `DOM.getNodeForLocation` takes nothing else. `None` if none of it is.
fn middle(quad: &Value, (width, height): (f64, f64)) -> Option<(i32, i32)> {
    let corners: Vec<f64> = quad.as_array()?.iter().filter_map(Value::as_f64).collect();
    let (xs, ys): (Vec<f64>, Vec<f64>) = corners.as_chunks::<2>().0.iter().map(|[x, y]| (*x, *y)).unzip();
    let low = |values: &[f64]| values.iter().copied().fold(f64::INFINITY, f64::min);
    let high = |values: &[f64]| values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let (left, right) = (low(&xs).max(0.0), high(&xs).min(width));
    let (top, bottom) = (low(&ys).max(0.0), high(&ys).min(height));
    (right - left >= 1.0 && bottom - top >= 1.0).then(|| (pixel(left.midpoint(right)), pixel(top.midpoint(bottom))))
}

#[expect(clippy::cast_possible_truncation, reason = "a point in a window, which is far smaller than i32 holds")]
fn pixel(at: f64) -> i32 {
    at.floor() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_boxs_middle_is_of_what_of_it_the_window_shows_in_whole_pixels() {
        let window = (100.0, 50.0);

        let within = middle(&json!([10.0, 10.0, 31.5, 10.0, 31.5, 20.0, 10.0, 20.0]), window);
        let past_the_bottom = middle(&json!([0.0, 40.0, 20.0, 40.0, 20.0, 400.0, 0.0, 400.0]), window);
        let outside = middle(&json!([0.0, 60.0, 20.0, 60.0, 20.0, 80.0, 0.0, 80.0]), window);
        let flat = middle(&json!([0.0, 10.0, 20.0, 10.0, 20.0, 10.0, 0.0, 10.0]), window);

        assert_eq!((within, past_the_bottom), (Some((20, 15)), Some((10, 45))));
        assert_eq!((outside, flat), (None, None));
    }
}
