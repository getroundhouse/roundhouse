//! What a chat's helper uses apps through: Cua Driver in the product, and apps that exist only in its process in tests,
//! so what the helper does with what a driver says runs on any system.

use std::collections::HashMap;
use std::path::PathBuf;

use computer::{Element, ScrollDirection, WindowId};

/// Each call reaches the system's apps, or a test's pretend ones. An error is in the driver's words, which the helper
/// passes on to the agent.
pub(crate) trait Driver {
    type Error: std::fmt::Display;

    /// Opens a new instance of `app`, by its name or the path to its bundle, with `files` open in it, without bringing
    /// it in front of what the person is using. A new instance leaves alone any the person has open.
    async fn open(&self, app: &str, files: &[PathBuf]) -> Result<Opened, Self::Error>;

    /// It hasn't quit.
    fn is_running(&self, app: &Opened) -> bool;

    /// The app's windows a chat acts in, including those off screen and any panel that holds its focus, such as an
    /// alert, but not its menus, tooltips and the like.
    async fn windows(&self, pid: u32) -> Result<Vec<AppWindow>, Self::Error>;

    /// The window's elements, or only those whose role or name holds `find`, with their ancestors.
    async fn read(&self, window: Window, find: Option<&str>) -> Result<Read, Self::Error>;

    /// A picture of the window, whose pixels a click or scroll at a point is in after it. Its elements keep the numbers
    /// the window's last read gave them.
    async fn screenshot(&self, window: Window) -> Result<Screenshot, Self::Error>;

    /// Clicks without bringing the window in front.
    async fn click(&self, window: Window, at: At) -> Result<(), Self::Error>;

    /// Types `text` into the window, as keys pressed while it has the keyboard, without bringing it in front.
    async fn type_text(&self, window: Window, text: &str) -> Result<(), Self::Error>;

    /// Presses `key` with `modifiers` held, such as `cmd`, while the window has the keyboard, without bringing it in
    /// front.
    async fn press_key(&self, window: Window, key: &str, modifiers: Vec<String>) -> Result<(), Self::Error>;

    /// Sets the value of the element `token` names, from a read of the window.
    async fn set_value(&self, window: Window, token: &str, value: &str) -> Result<(), Self::Error>;

    /// Scrolls what's under the element or point a few lines, without bringing the window in front.
    async fn scroll(&self, window: Window, direction: ScrollDirection, at: At) -> Result<(), Self::Error>;

    /// Chooses the item at the end of `path` in the app's menus, without bringing the app in front.
    async fn choose_menu_item(&self, window: Window, path: &[String]) -> Result<(), Self::Error>;

    /// Whether this process may read and act in other apps' windows, as Accessibility lets it on a Mac.
    #[cfg(target_os = "macos")]
    async fn has_accessibility(&self) -> Result<bool, Self::Error>;

    /// Makes a display of `width` by `height` pixels for this driver's windows, which goes as the driver ends.
    #[cfg(target_os = "macos")]
    async fn make_display(&self, name: &str, width: u32, height: u32) -> Result<Frame, Self::Error>;

    #[cfg(target_os = "macos")]
    async fn move_window(&self, window: Window, to: Frame) -> Result<(), Self::Error>;

    /// Ends what it uses apps through, which on a Mac removes the display, as the process ending would.
    fn end(self);
}

/// A window of an app the driver opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    pub(crate) pid: u32,
    pub(crate) id: WindowId,
}

/// Where in a window to click or scroll.
pub(crate) enum At {
    /// An element, by the token a read of the window gave it.
    Element(String),
    /// A point in the window's last screenshot, in its pixels from the top left.
    Point { x: f64, y: f64 },
}

/// A picture of a window.
pub(crate) struct Screenshot {
    /// In base64.
    pub(crate) png: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) title: Option<String>,
}

/// Where a window or a display is on the desktop, which spans every display, in points from the top left of the main
/// one.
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
    /// When its process started, where the driver can tell, so that another process given its PID once it quits isn't
    /// taken for it.
    pub(crate) started: Option<String>,
}

/// One of an app's windows, as the driver lists it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AppWindow {
    pub(crate) id: WindowId,
    pub(crate) title: String,
    pub(crate) frame: Frame,
}

/// What a read of a window found.
pub(crate) struct Read {
    pub(crate) title: Option<String>,
    /// Each element on a row, with its number in brackets, as an agent reads it.
    pub(crate) tree: String,
    /// What each element's number names, of those an action can name.
    pub(crate) elements: HashMap<Element, Named>,
}

/// An element as a read found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    /// What the driver acts on it by, until the window's next read.
    pub(crate) token: String,
    /// What a person would call it, such as a button's title.
    pub(crate) name: Option<String>,
}
