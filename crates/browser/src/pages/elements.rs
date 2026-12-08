use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::client::{CommandError, SessionId};
use crate::contexts::{ANSWERED_WITHIN, BackendNodeId, ElementNumber, Named, Node, Tab, TargetId, Unnumbered};

/// The roles of what a person can act on: click, type in, choose or move.
const ACTIONABLE: [&str; 20] = [
    "button",
    "link",
    "textbox",
    "searchbox",
    "combobox",
    "listbox",
    "checkbox",
    "radio",
    "switch",
    "slider",
    "spinbutton",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "option",
    "tab",
    "treeitem",
    "textarea",
    "ListBoxOption",
    "MenuListOption",
];

/// The states said beside an element's role and name, by the names Chrome's accessibility tree gives them.
const STATES: [&str; 6] = ["checked", "pressed", "expanded", "selected", "disabled", "required"];

/// An element of the page a person can act on, from the accessibility tree, with the number it's acted on by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub number: ElementNumber,
    /// As the accessibility tree has it, such as `button` or `textbox`.
    pub role: String,
    pub name: String,
    /// What's typed or chosen in it, for a field.
    pub value: Option<String>,
    /// Such as `checked` or `expanded`, for the states that are true, or `checked=mixed`.
    pub states: Vec<String>,
    /// In a frame from another site, such as a payment form.
    pub in_frame: bool,
}

/// Why a number doesn't find its element.
#[derive(Debug, thiserror::Error)]
pub enum ElementError {
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error("the number isn't one snapshot gave on this page")]
    Unnumbered(Unnumbered),
    /// The page removed it, or replaced it, as a page that draws itself again does.
    #[error("the element is no longer on the page")]
    Gone,
}

/// An element a number found, still on its page, to act on.
#[derive(Clone, Debug)]
pub struct Found {
    pub number: ElementNumber,
    /// The session of the frame it's in.
    pub(crate) session: SessionId,
    /// The page's own handle on it, good until the page goes.
    pub(crate) object: String,
    pub(crate) node: Node,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AxNode {
    node_id: String,
    parent_id: Option<String>,
    #[serde(default)]
    child_ids: Vec<String>,
    #[serde(default)]
    ignored: bool,
    role: Option<AxValue>,
    name: Option<AxValue>,
    value: Option<AxValue>,
    #[serde(default)]
    properties: Vec<AxProperty>,
    #[serde(rename = "backendDOMNodeId")]
    backend: Option<i64>,
}

#[derive(Deserialize)]
struct AxValue {
    #[serde(default)]
    value: Value,
}

#[derive(Deserialize)]
struct AxProperty {
    name: String,
    value: AxValue,
}

impl Tab {
    /// What a person can act on in the page, numbered, in the page's order, with those of each frame where the frame
    /// is. A number given on this page before is given again. `None` if a dialog holds the page, which Chrome reads the
    /// elements of through.
    pub async fn elements(&self, until: Instant) -> Result<Option<Vec<Element>>, CommandError> {
        let document = self.page().borrow().document;
        let mut found = Vec::new();
        let Some(nodes) = self.unless_dialog(self.tree(self.session(), json!({}), until)).await? else {
            return Ok(None);
        };
        for node in nodes {
            if node.role.as_ref().and_then(|role| role.value.as_str()) == Some("Iframe")
                && let Some(backend) = node.backend
            {
                found.extend(self.framed(BackendNodeId(backend), until).await);
            } else if let Some(element) = actionable(&node) {
                found.push((None, element));
            }
        }
        let numbered = found.into_iter().filter_map(|(frame, (backend, mut element))| {
            let node = Node { frame, backend };
            let named = Named { role: element.role.clone(), name: element.name.clone() };
            element.number = self.with_numbers(|numbers| numbers.number(document, node, named))?;
            Some(element)
        });
        Ok(Some(numbered.collect()))
    }

    /// The element `number` was given, if it's still on the page. A number from a page the tab has left finds nothing,
    /// though the page came back.
    pub async fn element(&self, number: ElementNumber, until: Instant) -> Result<Found, ElementError> {
        let document = self.page().borrow().document;
        let node = self.with_numbers(|numbers| numbers.node(document, number)).ok_or(CommandError::Closed)?;
        let node = node.map_err(ElementError::Unnumbered)?;
        let session = match &node.frame {
            Some(frame) => self.frame_session(frame, until).await.map_err(|_| ElementError::Gone)?,
            None => self.session().clone(),
        };
        let client = self.client()?;
        let limit = until.saturating_duration_since(Instant::now());
        let resolving = json!({ "backendNodeId": node.backend.0 });
        let Ok(mut resolved) = client.send("DOM.resolveNode", resolving, Some(&session), limit).await else {
            return Err(ElementError::Gone);
        };
        let object = resolved["object"]["objectId"].take();
        let object = object.as_str().ok_or(ElementError::Gone)?.to_string();
        let found = Found { number, session, object, node };
        let connected = self.call_on(&found, "function() { return this.isConnected }", until).await?;
        if connected == Value::Bool(true) { Ok(found) } else { Err(ElementError::Gone) }
    }

    /// What the element `number` was given to is, as the last snapshot of this page listed it, which asks the page
    /// nothing. `None` for a number no snapshot of this page gave.
    pub fn named(&self, number: ElementNumber) -> Option<Named> {
        let document = self.page().borrow().document;
        self.with_numbers(|numbers| numbers.named(document, number).cloned()).flatten()
    }

    /// What `function`, a JavaScript function's declaration, returns, called with the element as `this`, by value.
    pub async fn call_on(&self, found: &Found, function: &str, until: Instant) -> Result<Value, CommandError> {
        self.call_with(found, function, &[], until).await
    }

    /// As [`Tab::call_on`], with `given` as the function's arguments.
    pub(crate) async fn call_with(
        &self,
        found: &Found,
        function: &str,
        given: &[Value],
        until: Instant,
    ) -> Result<Value, CommandError> {
        let arguments: Vec<Value> = given.iter().map(|value| json!({ "value": value })).collect();
        let calling = json!({
            "objectId": found.object,
            "functionDeclaration": function,
            "arguments": arguments,
            "returnByValue": true,
        });
        let limit = until.saturating_duration_since(Instant::now());
        let mut called = self.client()?.send("Runtime.callFunctionOn", calling, Some(&found.session), limit).await?;
        Ok(called["result"]["value"].take())
    }

    async fn tree(&self, session: &SessionId, params: Value, until: Instant) -> Result<Vec<AxNode>, CommandError> {
        const METHOD: &str = "Accessibility.getFullAXTree";
        let limit = until.saturating_duration_since(Instant::now());
        let mut tree = self.client()?.send(METHOD, params, Some(session), limit).await?;
        let nodes = serde_json::from_value(tree["nodes"].take())
            .map_err(|_| CommandError::Unexpected { method: METHOD.to_string() })?;
        Ok(in_page_order(nodes))
    }

    /// The elements of the frame the element `owner` holds. One of the page's site is in the tab's session, and one
    /// from another site in a separate target's. A frame that went meanwhile has none.
    async fn framed(&self, owner: BackendNodeId, until: Instant) -> Vec<(Option<TargetId>, (BackendNodeId, Element))> {
        let limit = until.saturating_duration_since(Instant::now());
        let Ok(client) = self.client() else { return Vec::new() };
        let described =
            client.send("DOM.describeNode", json!({ "backendNodeId": owner.0 }), Some(self.session()), limit);
        let Some(frame) = described.await.ok().and_then(|said| said["node"]["frameId"].as_str().map(str::to_string))
        else {
            return Vec::new();
        };
        let (frame, nodes) = if let Ok(nodes) = self.tree(self.session(), json!({ "frameId": frame }), until).await {
            (None, nodes)
        } else {
            let frame = TargetId(frame);
            let Ok(session) = self.frame_session(&frame, until).await else { return Vec::new() };
            let nodes = self.tree(&session, json!({}), until).await;
            let detaching = json!({ "sessionId": session });
            let _ = client.send("Target.detachFromTarget", detaching, None, ANSWERED_WITHIN).await;
            let Ok(nodes) = nodes else { return Vec::new() };
            (Some(frame), nodes)
        };
        let in_frame = frame.is_some();
        nodes
            .iter()
            .filter_map(actionable)
            .map(|(backend, element)| (frame.clone(), (backend, Element { in_frame, ..element })))
            .collect()
    }

    /// A session of the frame from another site whose target is `frame`, which Chrome runs apart from its page.
    pub(crate) async fn frame_session(&self, frame: &TargetId, until: Instant) -> Result<SessionId, CommandError> {
        const METHOD: &str = "Target.attachToTarget";
        let limit = until.saturating_duration_since(Instant::now());
        let attaching = json!({ "targetId": frame, "flatten": true });
        let mut attached = self.client()?.send(METHOD, attaching, None, limit).await?;
        serde_json::from_value(attached["sessionId"].take())
            .map_err(|_| CommandError::Unexpected { method: METHOD.to_string() })
    }
}

/// The nodes in the order the page has them, from each root down, as Chrome lists them level by level.
fn in_page_order(nodes: Vec<AxNode>) -> Vec<AxNode> {
    let mut by_id: HashMap<String, AxNode> = nodes.into_iter().map(|node| (node.node_id.clone(), node)).collect();
    let mut roots: Vec<String> =
        by_id.values().filter(|node| node.parent_id.is_none()).map(|node| node.node_id.clone()).collect();
    roots.sort();
    let mut ordered = Vec::with_capacity(by_id.len());
    let mut next: Vec<String> = roots.into_iter().rev().collect();
    while let Some(id) = next.pop() {
        let Some(node) = by_id.remove(&id) else { continue };
        next.extend(node.child_ids.iter().rev().cloned());
        ordered.push(node);
    }
    ordered
}

/// The element `node` is, if a person can act on it, with its number still to give.
fn actionable(node: &AxNode) -> Option<(BackendNodeId, Element)> {
    let role = node.role.as_ref()?.value.as_str()?;
    if node.ignored || !ACTIONABLE.contains(&role) {
        return None;
    }
    let backend = BackendNodeId(node.backend?);
    let text = |value: Option<&AxValue>| match value.map(|value| &value.value) {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    };
    let states = node.properties.iter().filter(|property| STATES.contains(&property.name.as_str()));
    // A state is true, false, or a word, as `checked` can be `mixed`.
    let states = states.filter_map(|property| match &property.value.value {
        Value::Bool(true) => Some(property.name.clone()),
        Value::String(state) if state == "true" => Some(property.name.clone()),
        Value::String(state) if state != "false" => Some(format!("{}={state}", property.name)),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) | Value::Object(_) => None,
    });
    let element = Element {
        number: ElementNumber(0),
        role: role.to_string(),
        name: text(node.name.as_ref()).unwrap_or_default(),
        value: text(node.value.as_ref()).filter(|value| !value.is_empty()),
        states: states.collect(),
        in_frame: false,
    };
    Some((backend, element))
}
