use std::path::PathBuf;
use std::sync::Arc;

#[cfg(target_os = "macos")]
use cua_driver_contract::SetWindowFrameInput;
use cua_driver_contract::{
    ActionTarget, ClickInput, ClickPosition, GetWindowStateInput, InputDeliveryMode, ListWindowsInput, TypeTextInput,
    WindowInfo, WindowStateOutput,
};
use cua_driver_sdk::{
    ConfiguredDriverOptions, CuaDriver, CuaDriverSession, DriverError, RuntimeAuthorizationOptions,
    SessionPermissionMode, ToolResult, TrustedSessionOptions,
};
use serde_json::{Value, json};

/// Ten years: longer than any chat lasts, and short enough for Cua to add to the time.
const SESSION_SECONDS: u64 = 10 * 365 * 24 * 60 * 60;

/// Cua Driver, running in this process. Everything it does is in one session that ends only with it, so the display it
/// makes lasts while the chat is idle. Cua's default session ends after five idle minutes, and takes the display.
pub(crate) struct Driver {
    session: Arc<CuaDriverSession>,
    /// Kept for as long as its session is used.
    _cua: Arc<CuaDriver>,
}

/// A window of an app the driver opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    pub(crate) pid: u32,
    pub(crate) id: u64,
}

/// Where a window or a display is on the desktop, which spans every display, in points from the top left of the main
/// one.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

#[cfg(target_os = "macos")]
impl Frame {
    pub(crate) fn holds(&self, other: &Frame) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.x + other.width <= self.x + self.width
            && other.y + other.height <= self.y + self.height
    }
}

/// An app the driver opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Opened {
    pub(crate) pid: u32,
    /// As the system names it, such as "TextEdit", whatever the app was opened by.
    pub(crate) name: String,
    /// When its process started, so that another process given its PID once it quits isn't taken for it.
    started: Option<String>,
}

impl Opened {
    /// It hasn't quit.
    pub(crate) fn is_running(&self) -> bool {
        self.started.is_some() && process::start_time(self.pid) == self.started
    }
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
}

impl Driver {
    pub(crate) fn start() -> Result<Self, Error> {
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
        Ok(Self { session, _cua: cua })
    }

    /// Whether this process may read and act in other apps' windows, as Accessibility lets it on a Mac.
    #[cfg(target_os = "macos")]
    pub(crate) async fn has_accessibility(&self) -> Result<bool, Error> {
        const TOOL: &str = "check_permissions";
        let answer = self.call(TOOL, &json!({})).await?;
        answer.get("accessibility").and_then(Value::as_bool).ok_or(Error::Unanswered { tool: TOOL, missing: "it" })
    }

    /// Opens a new instance of `app`, by its name or the path to its bundle, with `files` open in it, without bringing
    /// it in front of what the person is using. A new instance leaves alone any the person has open.
    pub(crate) async fn open(&self, app: &str, files: &[PathBuf]) -> Result<Opened, Error> {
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

    /// The app's windows, including those off screen.
    pub(crate) async fn windows(&self, pid: u32) -> Result<Vec<WindowInfo>, Error> {
        let listed = self.session.list_windows(ListWindowsInput { pid: Some(pid), on_screen_only: None }).await?;
        Ok(listed.windows)
    }

    #[cfg(target_os = "macos")]
    pub(crate) async fn move_window(&self, window: Window, to: Frame) -> Result<(), Error> {
        let input = SetWindowFrameInput {
            pid: window.pid,
            window_id: window.id,
            x: to.x,
            y: to.y,
            width: to.width,
            height: to.height,
            session: None,
        };
        succeeded("set_window_frame", self.session.set_window_frame(input).await?)
    }

    /// The window's elements, as a tree an agent reads, with each one's number and the token Cua acts on it by, or only
    /// those whose role or name holds `find`, with their ancestors.
    pub(crate) async fn read(&self, window: Window, find: Option<&str>) -> Result<WindowStateOutput, Error> {
        let input = GetWindowStateInput {
            pid: window.pid,
            window_id: window.id,
            session: None,
            query: find.map(str::to_owned),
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
        Ok(self.session.get_window_state(input).await?)
    }

    /// Clicks the element `token` names, from a read of the window, without bringing the window in front.
    pub(crate) async fn click(&self, window: Window, token: &str) -> Result<(), Error> {
        let input = ClickInput {
            target: ActionTarget::Window { pid: window.pid, window_id: window.id },
            position: ClickPosition::Element { element_token: token.to_owned() },
            delivery_mode: InputDeliveryMode::Background,
            session: None,
            button: None,
            count: None,
        };
        self.session.click(input).await?;
        Ok(())
    }

    /// Types `text` into the window, as keys pressed while it has the keyboard, without bringing it in front.
    pub(crate) async fn type_text(&self, window: Window, text: &str) -> Result<(), Error> {
        let input = TypeTextInput {
            text: text.to_owned(),
            target: Some(ActionTarget::Window { pid: window.pid, window_id: window.id }),
            scope: None,
            session: None,
        };
        succeeded("type_text", self.session.type_text(input).await?)
    }

    /// Makes a display of `width` by `height` pixels for this driver's windows, which Cua removes as the driver ends.
    #[cfg(target_os = "macos")]
    pub(crate) async fn make_display(&self, name: &str, width: u32, height: u32) -> Result<Frame, Error> {
        const TOOL: &str = "agent_display";
        let arguments = json!({ "action": "create", "name": name, "width": width, "height": height });
        let answer = self.call(TOOL, &arguments).await?;
        let edge =
            |name| answer.get(name).and_then(Value::as_f64).ok_or(Error::Unanswered { tool: TOOL, missing: name });
        Ok(Frame { x: edge("x")?, y: edge("y")?, width: edge("width")?, height: edge("height")? })
    }

    /// Ends the session, which removes the display, as the process ending would.
    pub(crate) fn end(self) {
        self.session.close();
    }

    /// A tool the SDK has no typed call for, which answers in JSON.
    async fn call(&self, tool: &'static str, arguments: &Value) -> Result<Value, Error> {
        let result = self.session.call_tool(tool.to_owned(), arguments.to_string()).await?;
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
