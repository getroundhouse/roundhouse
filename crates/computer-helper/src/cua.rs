//! The driver the product uses apps through: our copy of Cua Driver, running in the helper's process.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use computer::{Element, WindowId};
#[cfg(target_os = "macos")]
use cua_driver_contract::SetWindowFrameInput;
use cua_driver_contract::{
    ActionTarget, ClickInput, ClickPosition, GetWindowStateInput, HotkeyInput, InputDeliveryMode, InvokeMenuInput,
    ListWindowsInput, PressKeyInput, ScrollDirection, TypeTextInput, WindowInfo, WindowStateOutput,
};
use cua_driver_sdk::{
    ConfiguredDriverOptions, CuaDriver, CuaDriverSession, DriverError, RuntimeAuthorizationOptions,
    SessionPermissionMode, ToolResult, TrustedSessionOptions,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite};

use crate::driver::{AppWindow, At, Driver, Frame, Named, Opened, Read, Screenshot, Window};

/// Says whether it can use apps, then answers each action written on `input`, until `input` closes.
pub async fn serve(input: impl AsyncBufRead + Unpin, output: impl AsyncWrite + Unpin) -> std::io::Result<()> {
    let driver = Cua::start().map_err(|e| format!("Roundhouse couldn't start what it uses apps through: {e}"));
    crate::chat::serve(driver, input, output).await
}

/// Ten years: longer than any chat lasts, and short enough for Cua to add to the time.
const SESSION_SECONDS: u64 = 10 * 365 * 24 * 60 * 60;

/// Everything it does is in one session that ends only with it, so the display it makes lasts while the chat is idle.
/// Cua's default session ends after five idle minutes, and takes the display.
pub(crate) struct Cua {
    session: Arc<CuaDriverSession>,
    /// Kept for as long as its session is used.
    _driver: Arc<CuaDriver>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error(transparent)]
    Driver(#[from] DriverError),
    #[error("{tool} failed: {message}")]
    Failed { tool: &'static str, message: String },
    #[error("{tool} answered without {missing}")]
    Unanswered { tool: &'static str, missing: &'static str },
    #[error("{tool}'s answer isn't JSON: {source}")]
    Garbled { tool: &'static str, source: serde_json::Error },
    #[error("{} isn't UTF-8, which the driver takes paths in", .0.display())]
    NotUtf8(PathBuf),
    #[error("get_window_state answered with a {0} image, not a PNG")]
    NotPng(String),
}

impl Cua {
    fn start() -> Result<Self, Error> {
        let cua = CuaDriver::create_configured(ConfiguredDriverOptions {
            claude_code_compatibility: false,
            authorization: RuntimeAuthorizationOptions {
                allowed_modes: vec![SessionPermissionMode::Standard],
                compatibility_mode: SessionPermissionMode::Standard,
                compatibility_capability_manifest_path: None,
                compatibility_bounded_manifest_path: None,
                unrestricted_acknowledged: false,
                max_session_ttl_seconds: SESSION_SECONDS,
                max_idle_ttl_seconds: SESSION_SECONDS,
            },
        })?;
        let session = cua.create_trusted_session(TrustedSessionOptions {
            public_session: "chat".to_owned(),
            mode: SessionPermissionMode::Standard,
            ttl_seconds: SESSION_SECONDS,
            idle_ttl_seconds: SESSION_SECONDS,
            capability_manifest_path: None,
            bounded_manifest_path: None,
        })?;
        Ok(Self { session, _driver: cua })
    }

    async fn window_state(&self, window: Window, find: Option<&str>, read: Look) -> Result<WindowStateOutput, Error> {
        let input = GetWindowStateInput {
            pid: window.pid,
            window_id: window.id.0,
            session: None,
            query: find.map(str::to_owned),
            include_accessibility_tree: Some(read == Look::Elements),
            include_screenshot: Some(read == Look::Picture),
            screenshot_out_file: None,
            max_elements: None,
            max_depth: None,
            max_dimension: None,
            max_image_dimension: None,
            timeout_ms: None,
            tree_format: None,
            since: None,
            verbose: None,
            full_output: None,
        };
        Ok(self.session.get_window_state(input).await?)
    }

    /// A tool the SDK has no typed call for, which answers in JSON.
    async fn call(&self, tool: &'static str, arguments: &Value) -> Result<Value, Error> {
        let result = self.call_tool(tool, arguments).await?;
        let answer = result.structured_json.ok_or(Error::Unanswered { tool, missing: "its answer" })?;
        serde_json::from_str(&answer).map_err(|source| Error::Garbled { tool, source })
    }

    /// A tool the SDK has no typed call for, or none that takes these arguments.
    async fn call_tool(&self, tool: &'static str, arguments: &Value) -> Result<ToolResult, Error> {
        let result = self.session.call_tool(tool.to_owned(), arguments.to_string()).await?;
        if result.is_error { Err(Error::Failed { tool, message: result.text }) } else { Ok(result) }
    }
}

impl Driver for Cua {
    type Error = Error;

    async fn open(&self, app: &str, files: &[PathBuf]) -> Result<Opened, Error> {
        const TOOL: &str = "launch_app";
        let urls = (files.iter())
            .map(|file| file.to_str().ok_or_else(|| Error::NotUtf8(file.clone())))
            .collect::<Result<Vec<_>, _>>()?;
        let arguments = json!({
            "name": app,
            "urls": urls,
            "creates_new_application_instance": true,
        });
        let answer = self.call(TOOL, &arguments).await?;
        let pid = (answer.get("pid").and_then(Value::as_u64))
            .and_then(|pid| u32::try_from(pid).ok())
            .ok_or(Error::Unanswered { tool: TOOL, missing: "the app's process" })?;
        let name = answer.get("name").and_then(Value::as_str).unwrap_or(app).to_owned();
        Ok(Opened { pid, name, started: process::start_time(pid) })
    }

    fn is_running(&self, app: &Opened) -> bool {
        app.started.is_some() && process::start_time(app.pid) == app.started
    }

    async fn windows(&self, pid: u32) -> Result<Vec<AppWindow>, Error> {
        let listed = self.session.list_windows(ListWindowsInput { pid: Some(pid), on_screen_only: None }).await?;
        Ok(listed.windows.into_iter().filter(is_acted_in).map(app_window).collect())
    }

    async fn read(&self, window: Window, find: Option<&str>) -> Result<Read, Error> {
        let state = self.window_state(window, find, Look::Elements).await?;
        let elements = (state.elements.unwrap_or_default().into_iter())
            .filter_map(|element| {
                let token = element.element_token?;
                let name = element.label.filter(|label| !label.is_empty());
                Some((Element(element.element_index), Named { token, name }))
            })
            .collect::<HashMap<_, _>>();
        let tree = in_our_words(&state.tree_markdown.unwrap_or_default());
        Ok(Read { title: state.window_title, tree, elements })
    }

    async fn screenshot(&self, window: Window) -> Result<Screenshot, Error> {
        const TOOL: &str = "get_window_state";
        let mut state = self.window_state(window, None, Look::Picture).await?;
        let image = state.images.pop().ok_or(Error::Unanswered { tool: TOOL, missing: "a screenshot" })?;
        if image.mime_type != "image/png" {
            return Err(Error::NotPng(image.mime_type));
        }
        let size = state.screenshot_width.zip(state.screenshot_height);
        let (width, height) = size.ok_or(Error::Unanswered { tool: TOOL, missing: "the screenshot's size" })?;
        Ok(Screenshot { png: image.data_base64, width, height, title: state.window_title })
    }

    async fn click(&self, window: Window, at: At) -> Result<(), Error> {
        let input = ClickInput {
            target: target(window),
            position: match at {
                At::Element(element_token) => ClickPosition::Element { element_token },
                At::Point { x, y } => ClickPosition::Coordinates { x, y },
            },
            delivery_mode: InputDeliveryMode::Background,
            session: None,
            button: None,
            count: None,
        };
        self.session.click(input).await?;
        Ok(())
    }

    async fn type_text(&self, window: Window, text: &str) -> Result<(), Error> {
        let input = TypeTextInput { text: text.to_owned(), target: Some(target(window)), scope: None, session: None };
        succeeded("type_text", self.session.type_text(input).await?)
    }

    /// A shortcut for a menu item chooses the item, which keys sent to an app behind others don't reach.
    async fn press_key(&self, window: Window, key: &str, modifiers: Vec<String>) -> Result<(), Error> {
        if modifiers.is_empty() {
            let input = PressKeyInput {
                key: key.to_owned(),
                target: Some(target(window)),
                scope: None,
                session: None,
                modifiers: None,
            };
            return succeeded("press_key", self.session.press_key(input).await?);
        }
        let mut keys = modifiers;
        keys.push(key.to_owned());
        let input = HotkeyInput { keys, target: Some(target(window)), scope: None, session: None };
        succeeded("hotkey", self.session.hotkey(input).await?)
    }

    async fn set_value(&self, window: Window, token: &str, value: &str) -> Result<(), Error> {
        let arguments = json!({ "pid": window.pid, "element_token": token, "value": value });
        self.call_tool("set_value", &arguments).await.map(drop)
    }

    async fn scroll(&self, window: Window, direction: computer::ScrollDirection, at: At) -> Result<(), Error> {
        let direction = match direction {
            computer::ScrollDirection::Up => ScrollDirection::Up,
            computer::ScrollDirection::Down => ScrollDirection::Down,
            computer::ScrollDirection::Left => ScrollDirection::Left,
            computer::ScrollDirection::Right => ScrollDirection::Right,
        };
        let mut arguments = json!({
            "pid": window.pid,
            "window_id": window.id.0,
            "direction": direction.as_str(),
            "delivery_mode": "background",
        });
        // The SDK's typed scroll takes only a point.
        match at {
            At::Element(token) => arguments["element_token"] = json!(token),
            At::Point { x, y } => {
                arguments["x"] = json!(x);
                arguments["y"] = json!(y);
            }
        }
        self.call_tool("scroll", &arguments).await.map(drop)
    }

    /// For an item the app hasn't checked since it went behind others, Cua opens the menus above it, which macOS draws
    /// on the person's screen for a moment.
    async fn choose_menu_item(&self, window: Window, path: &[String]) -> Result<(), Error> {
        let input = InvokeMenuInput {
            pid: window.pid,
            window_id: window.id.0,
            path: path.to_vec(),
            delivery_mode: None,
            session: None,
        };
        succeeded("invoke_menu", self.session.invoke_menu(input).await?)
    }

    #[cfg(target_os = "macos")]
    async fn has_accessibility(&self) -> Result<bool, Error> {
        const TOOL: &str = "check_permissions";
        let answer = self.call(TOOL, &json!({})).await?;
        answer.get("accessibility").and_then(Value::as_bool).ok_or(Error::Unanswered { tool: TOOL, missing: "it" })
    }

    #[cfg(target_os = "macos")]
    async fn make_display(&self, name: &str, width: u32, height: u32) -> Result<Frame, Error> {
        const TOOL: &str = "agent_display";
        let arguments = json!({ "action": "create", "name": name, "width": width, "height": height });
        let answer = self.call(TOOL, &arguments).await?;
        let edge =
            |name| answer.get(name).and_then(Value::as_f64).ok_or(Error::Unanswered { tool: TOOL, missing: name });
        Ok(Frame { x: edge("x")?, y: edge("y")?, width: edge("width")?, height: edge("height")? })
    }

    #[cfg(target_os = "macos")]
    async fn move_window(&self, window: Window, to: Frame) -> Result<(), Error> {
        let input = SetWindowFrameInput {
            pid: window.pid,
            window_id: window.id.0,
            x: to.x,
            y: to.y,
            width: to.width,
            height: to.height,
            session: None,
        };
        succeeded("set_window_frame", self.session.set_window_frame(input).await?)
    }

    fn end(self) {
        self.session.close();
    }
}

/// What a look at a window gets.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    /// Its elements, each with a number and a token.
    Elements,
    /// A screenshot, leaving the elements' tokens as the last read gave them.
    Picture,
}

fn target(window: Window) -> ActionTarget {
    ActionTarget::Window { pid: window.pid, window_id: window.id.0 }
}

fn succeeded(tool: &'static str, result: ToolResult) -> Result<(), Error> {
    if result.is_error { Err(Error::Failed { tool, message: result.text }) } else { Ok(()) }
}

/// One of the app's windows, or a panel that holds its focus, such as an alert or an open or save panel, as Cua
/// lists without a PID. Its menus, tooltips and the like are windows on other layers, which go where the app puts
/// them, and the indicator macOS adds while something captures the app isn't one of its windows.
fn is_acted_in(window: &WindowInfo) -> bool {
    /// Where a Mac puts an app's panels.
    const PANEL_LAYER: i32 = 8;
    /// Smaller windows on that layer are the system's invisible helpers, as Cua says.
    const PANEL_EDGE: f64 = 40.0;
    let panel =
        window.layer == Some(PANEL_LAYER) && window.bounds.width >= PANEL_EDGE && window.bounds.height >= PANEL_EDGE;
    (window.layer.is_none_or(|layer| layer == 0) || panel) && window.kind.is_none() && window.minimized != Some(true)
}

/// Where Cua's note starts on the menu bar's row, which tells how to reach the items of closed menus with a tool of
/// Cua's, by a name no agent is given.
const CUAS_MENU_NOTE: &str = " (menus collapsed";

/// What the menu bar's row says instead, of the action that chooses a menu item.
const MENU_NOTE: &str = "(menus closed: their items aren't read, so choose one by its path of menu titles, and a title \
                         that isn't there is answered with the items that are)";

/// `tree` with the menu bar's row saying how to reach the items of closed menus by an action an agent has. From where
/// Cua's note starts, so a note Cua rewords after its first words is still replaced, and the rest is left as it is.
/// Cua writes its trees for its own tools, so the one note that names a tool of Cua's is reworded here, where its tree
/// becomes a read's. Cua's errors are left in its words, which #3709 is for.
fn in_our_words(tree: &str) -> String {
    let mut text = String::with_capacity(tree.len());
    for line in tree.lines() {
        match line.split_once(CUAS_MENU_NOTE) {
            Some((row, _)) if row.contains(" AXMenuBar") => _ = writeln!(text, "{row} {MENU_NOTE}"),
            _ => _ = writeln!(text, "{line}"),
        }
    }
    text
}

fn app_window(window: WindowInfo) -> AppWindow {
    let bounds = window.bounds;
    let frame = Frame { x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height };
    AppWindow { id: WindowId(window.window_id), title: window.title, frame }
}

#[cfg(test)]
mod tests {
    use super::{MENU_NOTE, in_our_words};

    /// A window's read, whose menu bar's row ends with Cua's note, and with a row that holds its first words.
    const READ: &str = "- [0] AXWindow \"notes.txt\"\n  - [1] AXTextArea = \"One (menus collapsed\"\n\
                        - [2] AXMenuBar [id=_NS:834 actions=[cancel]] (menus collapsed: closed menus are not read; run an item with invoke_menu \
                        path, which lists a level's items when a segment is not found)\n  - [3] AXMenuBarItem \"File\"\n";

    #[test]
    fn the_menu_bar_says_how_to_choose_an_item_by_an_action_an_agent_has() {
        let read = in_our_words(READ);

        let menu_bar = format!("- [2] AXMenuBar [id=_NS:834 actions=[cancel]] {MENU_NOTE}");
        let rows = ["- [0] AXWindow \"notes.txt\"", "  - [1] AXTextArea = \"One (menus collapsed\"", &menu_bar];
        assert_eq!(read, format!("{}\n  - [3] AXMenuBarItem \"File\"\n", rows.join("\n")));
    }
}
