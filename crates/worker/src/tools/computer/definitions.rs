//! The `computer` server's tools, which an agent sees, each one of the helper's actions.

use serde_json::{Value, json};

use crate::tools::definition::{Does, definition};

/// Told to the agent from its first turn, as the browser's are. *Unconfirmed.*
pub(crate) const INSTRUCTIONS: &str = "The apps on the computer this workspace runs on, for what only an app can do, \
    such as a document only an app opens, or an app's settings. On a Mac, this chat has a screen apart from the \
    person's, and opens a separate copy of each app it uses, so it never acts in a window the person has open.\n\n\
    `open_app` opens an app, with any files in it, and lists its windows, each with a number every other tool takes. \
    `read_window` numbers what's in a window, and `click`, `type` and `set_value` take an element by its number, which \
    stays its element's until the window is read again. `take_screenshot` shows the window, and `click` can take a \
    point in it instead. Read the window after an action to see what it did. Each call answers within about 30 \
    seconds, and the chat's first within about a minute, since it starts the chat's helper. If an app doesn't answer \
    in time, the helper is ended and the next call starts another, which can't reach the apps opened before it, so \
    open them again.";

/// Each tool, by the name an agent calls it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    OpenApp,
    ListWindows,
    ReadWindow,
    Click,
    Type,
    PressKey,
    SetValue,
    Scroll,
    ChooseMenuItem,
    TakeScreenshot,
}

impl Tool {
    /// In the order they're listed.
    pub(super) const ALL: [Self; 10] = [
        Self::OpenApp,
        Self::ListWindows,
        Self::ReadWindow,
        Self::Click,
        Self::Type,
        Self::PressKey,
        Self::SetValue,
        Self::Scroll,
        Self::ChooseMenuItem,
        Self::TakeScreenshot,
    ];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::OpenApp => "open_app",
            Self::ListWindows => "list_windows",
            Self::ReadWindow => "read_window",
            Self::Click => "click",
            Self::Type => "type",
            Self::PressKey => "press_key",
            Self::SetValue => "set_value",
            Self::Scroll => "scroll",
            Self::ChooseMenuItem => "choose_menu_item",
            Self::TakeScreenshot => "take_screenshot",
        }
    }

    pub(super) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.name() == name)
    }

    fn definition(self) -> Value {
        match self {
            Self::OpenApp => open_app(),
            Self::ListWindows => list_windows(),
            Self::ReadWindow => read_window(),
            Self::Click => click(),
            Self::Type => type_text(),
            Self::PressKey => press_key(),
            Self::SetValue => set_value(),
            Self::Scroll => scroll(),
            Self::ChooseMenuItem => choose_menu_item(),
            Self::TakeScreenshot => take_screenshot(),
        }
    }
}

fn open_app() -> Value {
    definition(
        Tool::OpenApp.name(),
        "Open an app",
        "Opens an app by name, such as `TextEdit`, or path, with `files` open in it, and lists its windows by number. \
         This requests a separate copy. On Windows a single-instance app can reuse an existing window.",
        &json!({
            "app": { "type": "string", "description": "The app's name, or the path to it." },
            "files": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Files to open in it, each a path, absolute or from the workspace's folder.",
            },
        }),
        &["app"],
        Does::MovesFurther,
    )
}

fn list_windows() -> Value {
    definition(
        Tool::ListWindows.name(),
        "List windows",
        "Lists the windows of the apps this chat opened, or only of the one called `app`, each with its number. A chat \
         acts only in the apps it opened.",
        &json!({ "app": { "type": "string", "description": "An app's name, to list only its windows." } }),
        &[],
        Does::Reads,
    )
}

fn read_window() -> Value {
    definition(
        Tool::ReadWindow.name(),
        "Read a window",
        "Lists a window's elements, as the app gives them to assistive technology, each with a number the tools that \
         act take, or only those whose role or name holds `find`, with what they're in. A number stays its element's \
         until the window is read again.",
        &json!({
            "window": window(),
            "find": { "type": "string", "description": "Words an element's role or name holds." },
        }),
        &["window"],
        Does::Reads,
    )
}

fn click() -> Value {
    definition(
        Tool::Click.name(),
        "Click",
        "Clicks an element `read_window` numbered, or a point in the window's last screenshot, from its top left, in \
         its pixels. Give `element`, or `x` and `y`.",
        &json!({
            "window": window(),
            "element": element("The element's number, as `read_window` lists it."),
            "x": { "type": "number", "description": "Pixels from the screenshot's left edge." },
            "y": { "type": "number", "description": "Pixels from the screenshot's top edge." },
        }),
        &["window"],
        Does::Acts,
    )
}

fn type_text() -> Value {
    definition(
        Tool::Type.name(),
        "Type",
        "Clicks `element` if given, then types `text` where the window has keyboard focus. On Windows, an unfocused \
         window can accept text in its only editable field. If typing is refused, try `set_value` to replace a field's text.",
        &json!({
            "window": window(),
            "text": { "type": "string", "description": "What to type." },
            "element": element("The element to click first, as `read_window` numbers it."),
        }),
        &["window", "text"],
        Does::Acts,
    )
}

fn press_key() -> Value {
    definition(
        Tool::PressKey.name(),
        "Press a key",
        "Presses a key or shortcut in the window, such as `cmd+s` on a Mac or `ctrl+s` on Windows. A shortcut can \
         choose a menu item. If the app can't take the shortcut in the background, try `choose_menu_item` by title.",
        &json!({
            "window": window(),
            "key": {
                "type": "string",
                "description": "A key's name, such as `return`, `escape`, `tab`, `delete` or `down`, after any of \
                    `cmd`, `ctrl`, `alt` and `shift` joined by `+`, as `cmd+shift+s`, with `cmd++` for the plus key.",
            },
        }),
        &["window", "key"],
        Does::Acts,
    )
}

fn set_value() -> Value {
    definition(
        Tool::SetValue.name(),
        "Set a value",
        "Sets an element's value without typing, such as a field's text, a slider's position, or the item a pop-up \
         menu shows. On Windows, a covered Chromium window can refuse the change.",
        &json!({
            "window": window(),
            "element": element("The element's number, as `read_window` lists it."),
            "value": { "type": "string", "description": "What the element is to hold." },
        }),
        &["window", "element", "value"],
        Does::Acts,
    )
}

fn scroll() -> Value {
    definition(
        Tool::Scroll.name(),
        "Scroll",
        "Scrolls at `element`, or at the middle of the window on a Mac. On Windows give an element, since the \
         window can't take a scroll at a point in the background.",
        &json!({
            "window": window(),
            "direction": { "type": "string", "enum": ["up", "down", "left", "right"] },
            "element": element("The element to scroll, as `read_window` numbers it."),
        }),
        &["window", "direction"],
        Does::MovesFurther,
    )
}

fn choose_menu_item() -> Value {
    definition(
        Tool::ChooseMenuItem.name(),
        "Choose a menu item",
        "Chooses an item in the app's menus by the titles leading to it, such as `[\"File\", \"Save As…\"]`. Read the \
         window after, since an app behind others doesn't always do what an item says.",
        &json!({
            "window": window(),
            "path": {
                "type": "array",
                "items": { "type": "string" },
                "minItems": 1,
                "description": "The menu's title, then each item's to the one to choose.",
            },
        }),
        &["window", "path"],
        Does::Acts,
    )
}

fn take_screenshot() -> Value {
    definition(
        Tool::TakeScreenshot.name(),
        "Take a screenshot",
        "A picture of the window, whose pixels `click` takes a point in.",
        &json!({ "window": window() }),
        &["window"],
        Does::Reads,
    )
}

fn window() -> Value {
    json!({
        "type": "integer",
        "minimum": 0,
        "description": "The window's number, as `open_app` and `list_windows` list it.",
    })
}

fn element(about: &str) -> Value {
    json!({ "type": "integer", "minimum": 0, "description": about })
}

/// Every tool, in the order they're listed.
pub(crate) fn definitions() -> Vec<Value> {
    Tool::ALL.into_iter().map(Tool::definition).collect()
}
