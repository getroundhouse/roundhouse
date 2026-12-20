//! A call's input, read into the helper's action, or why it can't be.

use std::path::Path;

use computer::{Action, Element, ScrollDirection, Spot, WindowId};
use serde::Deserialize as _;
use serde_json::{Map, Value};

use super::definitions::Tool;
use crate::tools::input::{Input, Unread, number_of};

/// Files named by a path from the workspace's folder are opened from `worktree`.
pub(super) fn action_of(params: &Map<String, Value>, worktree: &Path) -> Result<Action, Unread> {
    let input = Input::of(params);
    let named = params.get("name").and_then(Value::as_str).and_then(Tool::named);
    Ok(match named.ok_or(Unread::Unknown)? {
        Tool::OpenApp => Action::Open {
            app: input.needed("app", "`app` is the app's name, as text.", "Give `app`, the app's name.")?,
            files: files_of(input.given("files"))?.into_iter().map(|file| worktree.join(file)).collect(),
        },
        Tool::ListWindows => Action::Windows { app: input.text("app", "`app` is an app's name, as text.")? },
        Tool::ReadWindow => {
            Action::Read { window: window(&input)?, find: input.text("find", "`find` is words, as text.")? }
        }
        Tool::Click => Action::Click { window: window(&input)?, at: spot(&input)? },
        Tool::Type => Action::Type {
            window: window(&input)?,
            text: input.needed("text", "`text` is what to type, as text.", "Give `text`, what to type.")?,
            into: input.given("element").map(element_of).transpose()?,
        },
        Tool::PressKey => Action::PressKey {
            window: window(&input)?,
            key: input.needed("key", "`key` is a key's name, as text.", "Give `key`, the key to press.")?,
        },
        Tool::SetValue => Action::SetValue {
            window: window(&input)?,
            element: element_of(input.given("element").ok_or(Unread::Failed(ELEMENT))?)?,
            value: input.needed("value", "`value` is text.", "Give `value`, what the element is to hold.")?,
        },
        Tool::Scroll => Action::Scroll {
            window: window(&input)?,
            direction: input
                .given("direction")
                .and_then(|given| ScrollDirection::deserialize(given).ok())
                .ok_or(Unread::Failed("Give `direction`: `up`, `down`, `left` or `right`."))?,
            at: input.given("element").map(element_of).transpose()?,
        },
        Tool::ChooseMenuItem => Action::ChooseMenuItem { window: window(&input)?, path: path_of(input.given("path"))? },
        Tool::TakeScreenshot => Action::Screenshot { window: window(&input)? },
    })
}

const ELEMENT: &str = "Give `element`, a number `read_window` gave.";

fn window(input: &Input<'_>) -> Result<WindowId, Unread> {
    const WINDOW: &str = "Give `window`, a number `open_app` or `list_windows` gave.";
    input.given("window").and_then(number_of).map(WindowId).ok_or(Unread::Failed(WINDOW))
}

fn element_of(given: &Value) -> Result<Element, Unread> {
    number_of(given).map(Element).ok_or(Unread::Failed("`element` is a number `read_window` gave."))
}

/// An element, or else a point in the window's last screenshot.
fn spot(input: &Input<'_>) -> Result<Spot, Unread> {
    const WHERE: &str = "Give `element`, a number `read_window` gave, or `x` and `y`, a point in the window's last \
        screenshot.";
    if let Some(element) = input.given("element") {
        return element_of(element).map(Spot::Element);
    }
    let coordinate = |name: &str| input.given(name).and_then(coordinate_of).filter(|at| at.is_finite() && *at >= 0.0);
    match (coordinate("x"), coordinate("y")) {
        (Some(x), Some(y)) => Ok(Spot::Point { x, y }),
        _ => Err(Unread::Failed(WHERE)),
    }
}

/// A coordinate, which a model sometimes gives as text, as it does a number.
fn coordinate_of(given: &Value) -> Option<f64> {
    given.as_f64().or_else(|| given.as_str().and_then(|text| text.trim().parse().ok()))
}

/// No path is read from the home folder, since `~` is the shell's and the worker has none, so one is refused rather
/// than looked for in the workspace's folder, as is an empty path, which would open the folder itself.
fn files_of(given: Option<&Value>) -> Result<Vec<String>, Unread> {
    const FILES: &str = "`files` is a list of paths, each as text, absolute or from the workspace's folder, and none \
        from `~`.";
    let Some(given) = given else { return Ok(Vec::new()) };
    let files = given.as_array().ok_or(Unread::Failed(FILES))?;
    let path =
        |file: &Value| file.as_str().filter(|path| !path.is_empty() && !path.starts_with('~')).map(str::to_owned);
    files.iter().map(|file| path(file).ok_or(Unread::Failed(FILES))).collect()
}

fn path_of(given: Option<&Value>) -> Result<Vec<String>, Unread> {
    const PATH: &str = "Give `path`, a list of the titles leading to the item, such as [\"File\", \"Save As…\"].";
    let titles = given.and_then(Value::as_array).filter(|titles| !titles.is_empty()).ok_or(Unread::Failed(PATH))?;
    titles.iter().map(|title| title.as_str().map(str::to_owned).ok_or(Unread::Failed(PATH))).collect()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use computer::{Action, Element, ScrollDirection, Spot, WindowId};
    use serde_json::json;

    use super::action_of;

    /// Each tool's input, with a window, an element and a point given in numbers or text, read into the action the
    /// helper is given, and files named from the workspace's folder opened from it.
    #[test]
    fn each_call_is_read_into_its_action() {
        let window = WindowId(7);
        let files = vec![PathBuf::from("/the/worktree/notes.txt"), PathBuf::from("/a.txt")];
        let menu = vec!["File".to_owned(), "Save".to_owned()];
        let calls = [
            ("open_app", json!({ "app": "TextEdit", "files": ["notes.txt", "/a.txt"] })),
            ("list_windows", json!({ "app": "TextEdit" })),
            ("read_window", json!({ "window": "7", "find": "Save" })),
            ("click", json!({ "window": 7, "x": 12.5, "y": "30" })),
            ("click", json!({ "window": 7, "element": "3" })),
            ("type", json!({ "window": 7, "text": "Hi", "element": 2 })),
            ("press_key", json!({ "window": 7, "key": "cmd+s" })),
            ("set_value", json!({ "window": 7, "element": 1, "value": "Ada" })),
            ("scroll", json!({ "window": 7, "direction": "left", "element": 4 })),
            ("choose_menu_item", json!({ "window": 7, "path": menu })),
            ("take_screenshot", json!({ "window": 7 })),
        ];

        let read = calls.map(|(tool, arguments)| {
            let params = json!({ "name": tool, "arguments": arguments });
            action_of(params.as_object().unwrap(), Path::new("/the/worktree")).ok()
        });

        let text = |text: &str| text.to_owned();
        let actions = [
            Action::Open { app: text("TextEdit"), files },
            Action::Windows { app: Some(text("TextEdit")) },
            Action::Read { window, find: Some(text("Save")) },
            Action::Click { window, at: Spot::Point { x: 12.5, y: 30.0 } },
            Action::Click { window, at: Spot::Element(Element(3)) },
            Action::Type { window, text: text("Hi"), into: Some(Element(2)) },
            Action::PressKey { window, key: text("cmd+s") },
            Action::SetValue { window, element: Element(1), value: text("Ada") },
            Action::Scroll { window, direction: ScrollDirection::Left, at: Some(Element(4)) },
            Action::ChooseMenuItem { window, path: menu },
            Action::Screenshot { window },
        ];
        assert_eq!(read, actions.map(Some));
    }
}
