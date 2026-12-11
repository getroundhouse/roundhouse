use std::path::{Path, PathBuf};
use std::sync::Arc;

use cua_driver_contract::{ActionTarget, GetWindowStateInput, ListWindowsInput, SetWindowFrameInput, TypeTextInput};
use cua_driver_sdk::{CuaDriver, DriverError, ToolResult};
use serde_json::{Value, json};

/// Cua Driver, running in this process.
pub struct Driver {
    cua: Arc<CuaDriver>,
}

/// A window of an app the driver opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub pid: u32,
    pub id: u64,
}

/// Where a window or a display is on the desktop, which spans every display, in points from the top left of the main
/// one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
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
}

impl Driver {
    pub fn start() -> Result<Self, Error> {
        Ok(Self { cua: CuaDriver::create(None)? })
    }

    /// Opens `file` in a new instance of the app called `app`, without bringing it in front of what the person is
    /// using, and returns the instance's first window. A new instance leaves alone any the person has open.
    pub async fn open(&self, app: &str, file: &Path) -> Result<Window, Error> {
        const TOOL: &str = "launch_app";
        let file = file.to_str().ok_or_else(|| Error::NotUtf8(file.to_owned()))?;
        let arguments = json!({
            "name": app,
            "urls": [file],
            "creates_new_application_instance": true,
        });
        let answer = self.call(TOOL, &arguments).await?;
        let pid = (answer.get("pid").and_then(Value::as_u64))
            .and_then(|pid| u32::try_from(pid).ok())
            .ok_or(Error::Unanswered { tool: TOOL, missing: "the app's process" })?;
        let id = (answer.get("windows").and_then(Value::as_array))
            .and_then(|windows| windows.first())
            .and_then(|window| window.get("window_id"))
            .and_then(Value::as_u64)
            .ok_or(Error::Unanswered { tool: TOOL, missing: "a window" })?;
        Ok(Window { pid, id })
    }

    pub async fn move_window(&self, window: Window, to: Frame) -> Result<(), Error> {
        let input = SetWindowFrameInput {
            pid: window.pid,
            window_id: window.id,
            x: to.x,
            y: to.y,
            width: to.width,
            height: to.height,
            session: None,
        };
        succeeded("set_window_frame", self.cua.set_window_frame(input).await?)
    }

    /// Types `text` into the window, as keys pressed while it has the keyboard, without bringing it in front.
    pub async fn type_text(&self, window: Window, text: &str) -> Result<(), Error> {
        let input = TypeTextInput {
            text: text.to_owned(),
            target: Some(ActionTarget::Window { pid: window.pid, window_id: window.id }),
            scope: None,
            session: None,
        };
        succeeded("type_text", self.cua.type_text(input).await?)
    }

    /// What the window's elements hold, such as the text in a document, in the order the system lists them.
    pub async fn values(&self, window: Window) -> Result<Vec<String>, Error> {
        let input = GetWindowStateInput {
            pid: window.pid,
            window_id: window.id,
            session: None,
            query: None,
            include_accessibility_tree: Some(true),
            include_screenshot: Some(false),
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
        let state = self.cua.get_window_state(input).await?;
        Ok(state.elements.unwrap_or_default().into_iter().filter_map(|element| element.value).collect())
    }

    pub async fn frame(&self, window: Window) -> Result<Frame, Error> {
        let listed = self.cua.list_windows(ListWindowsInput { pid: Some(window.pid), on_screen_only: None }).await?;
        let bounds = (listed.windows.into_iter())
            .find(|listed| listed.window_id == window.id)
            .map(|listed| listed.bounds)
            .ok_or(Error::Unanswered { tool: "list_windows", missing: "the window" })?;
        Ok(Frame { x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height })
    }

    /// Makes a display of `width` by `height` pixels for this driver's windows. Cua removes it when the driver's
    /// session ends or idles out, or when this process ends.
    #[cfg(target_os = "macos")]
    pub async fn make_display(&self, name: &str, width: u32, height: u32) -> Result<Frame, Error> {
        const TOOL: &str = "agent_display";
        let arguments = json!({ "action": "create", "name": name, "width": width, "height": height });
        let answer = self.call(TOOL, &arguments).await?;
        let edge =
            |name| answer.get(name).and_then(Value::as_f64).ok_or(Error::Unanswered { tool: TOOL, missing: name });
        Ok(Frame { x: edge("x")?, y: edge("y")?, width: edge("width")?, height: edge("height")? })
    }

    /// A tool the SDK has no typed call for, which answers in JSON.
    async fn call(&self, tool: &'static str, arguments: &Value) -> Result<Value, Error> {
        let result = self.cua.call_tool(tool.to_owned(), arguments.to_string()).await?;
        if result.is_error {
            return Err(Error::Failed { tool, message: result.text });
        }
        let answer = result.structured_json.ok_or(Error::Unanswered { tool, missing: "its answer" })?;
        serde_json::from_str(&answer).map_err(|source| Error::Garbled { tool, source })
    }
}

fn succeeded(tool: &'static str, result: ToolResult) -> Result<(), Error> {
    if result.is_error { Err(Error::Failed { tool, message: result.text }) } else { Ok(()) }
}
