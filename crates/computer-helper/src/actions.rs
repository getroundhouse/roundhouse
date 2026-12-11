//! Each action a chat's helper takes, in the apps it opened.

use std::fmt::Write as _;
use std::path::PathBuf;

use computer::{Action, Answer, Element, Png, ScrollDirection, Spot, WindowId};
use cua_driver_contract::WindowInfo;

use crate::chat::{Chat, Named};
use crate::driver::{At, Opened};

impl Chat {
    pub(crate) async fn act(&mut self, action: Action) -> Answer {
        self.opened.retain(Opened::is_running);
        match action {
            Action::Open { app, files } => self.open(&app, &files).await,
            Action::Windows { app } => self.list(app.as_deref()).await,
            Action::Read { window, find } => self.read(window, find.as_deref()).await,
            Action::Click { window, at } => self.click(window, at).await,
            Action::Type { window, text, into } => self.type_text(window, &text, into).await,
            Action::PressKey { window, key } => self.press_key(window, &key).await,
            Action::SetValue { window, element, value } => self.set_value(window, element, &value).await,
            Action::Scroll { window, direction, at } => self.scroll(window, direction, at).await,
            Action::ChooseMenuItem { window, path } => self.choose_menu_item(window, &path).await,
            Action::Screenshot { window } => self.screenshot(window).await,
        }
    }

    async fn open(&mut self, app: &str, files: &[PathBuf]) -> Answer {
        let opened = match self.driver.open(app, files).await {
            Ok(opened) => opened,
            Err(e) => return Answer::failed(format!("Couldn't open {app}"), e.to_string()),
        };
        self.opened.push(opened.clone());
        let summary = format!("Opened {}", opened.name);
        match self.settle(&opened).await {
            Ok(windows) if windows.is_empty() => {
                Answer::done(&summary, format!("{summary}, which has no window yet. List its windows once it has one."))
            }
            Ok(windows) => Answer::done(&summary, format!("{summary}, with these windows:\n{}", listed(&windows))),
            Err(e) => Answer::failed(summary, format!("It opened, but its windows couldn't be listed: {e}")),
        }
    }

    async fn list(&mut self, app: Option<&str>) -> Answer {
        let apps: Vec<Opened> = (self.opened.iter())
            .filter(|opened| app.is_none_or(|app| opened.name.eq_ignore_ascii_case(app)))
            .cloned()
            .collect();
        let summary = match app {
            Some(app) => format!("Listed {app}'s windows"),
            None => "Listed the windows".to_owned(),
        };
        if apps.is_empty() {
            let why = match app {
                Some(app) => format!("This chat hasn't opened {app}. Open it first."),
                None => "This chat hasn't opened an app. Open one first.".to_owned(),
            };
            return Answer::failed(summary, why);
        }
        let mut text = String::new();
        for opened in &apps {
            match self.settle(opened).await {
                Ok(windows) if windows.is_empty() => _ = writeln!(text, "{} has no windows.", opened.name),
                Ok(windows) => _ = writeln!(text, "{}:\n{}", opened.name, listed(&windows)),
                Err(e) => return Answer::failed(summary, format!("{}'s windows couldn't be listed: {e}", opened.name)),
            }
        }
        Answer::done(summary, text)
    }

    async fn read(&mut self, id: WindowId, find: Option<&str>) -> Answer {
        let (window, app) = match self.window(id).await {
            Ok(found) => found,
            Err(answer) => return answer,
        };
        let state = match self.driver.read(window, find).await {
            Ok(state) => state,
            Err(e) => return Answer::failed(format!("Couldn't read a window of {app}"), e.to_string()),
        };
        let title = state.window_title.filter(|title| !title.is_empty()).unwrap_or_else(|| format!("window {}", id.0));
        let named = (state.elements.unwrap_or_default().into_iter())
            .filter_map(|element| {
                let token = element.element_token?;
                Some((element.element_index, Named { token, name: element.label.filter(|label| !label.is_empty()) }))
            })
            .collect();
        self.elements.insert(id, named);
        let tree = state.tree_markdown.unwrap_or_default();
        Answer::done(
            format!("Read {title} in {app}"),
            format!("{title} in {app}, each element with its number in brackets:\n{tree}"),
        )
    }

    async fn click(&mut self, id: WindowId, at: Spot) -> Answer {
        let (window, app) = match self.window(id).await {
            Ok(found) => found,
            Err(answer) => return answer,
        };
        let (at, summary) = match at {
            Spot::Element(element) => match self.named(id, element) {
                Ok(Named { token, name: Some(name) }) => (At::Element(token), format!("Clicked {name} in {app}")),
                Ok(Named { token, name: None }) => (At::Element(token), format!("Clicked in {app}")),
                Err(why) => return Answer::failed(format!("Couldn't click in {app}"), why),
            },
            Spot::Point { x, y } => (At::Point { x, y }, format!("Clicked in {app}")),
        };
        match self.driver.click(window, at).await {
            Ok(()) => Answer::done(&summary, format!("{summary}.")),
            Err(e) => Answer::failed(format!("Couldn't click in {app}"), e.to_string()),
        }
    }

    async fn type_text(&mut self, id: WindowId, text: &str, into: Option<Element>) -> Answer {
        let (window, app) = match self.window(id).await {
            Ok(found) => found,
            Err(answer) => return answer,
        };
        let mut place = app.clone();
        if let Some(element) = into {
            let named = match self.named(id, element) {
                Ok(named) => named,
                Err(why) => return Answer::failed(format!("Couldn't type in {app}"), why),
            };
            if let Some(name) = &named.name {
                place = format!("{name} in {app}");
            }
            if let Err(e) = self.driver.click(window, At::Element(named.token)).await {
                return Answer::failed(format!("Couldn't type in {place}"), e.to_string());
            }
        }
        let summary = format!("Typed in {place}");
        match self.driver.type_text(window, text).await {
            Ok(()) => Answer::done(&summary, format!("{summary}.")),
            Err(e) => Answer::failed(format!("Couldn't type in {place}"), e.to_string()),
        }
    }

    async fn press_key(&mut self, id: WindowId, keys: &str) -> Answer {
        let (window, app) = match self.window(id).await {
            Ok(found) => found,
            Err(answer) => return answer,
        };
        let (key, modifiers) = chord(keys);
        let summary = format!("Pressed {keys} in {app}");
        match self.driver.press_key(window, key, modifiers).await {
            Ok(()) => Answer::done(&summary, format!("{summary}.")),
            Err(e) => Answer::failed(format!("Couldn't press {keys} in {app}"), e.to_string()),
        }
    }

    async fn set_value(&mut self, id: WindowId, element: Element, value: &str) -> Answer {
        let (window, app) = match self.window(id).await {
            Ok(found) => found,
            Err(answer) => return answer,
        };
        let (token, summary) = match self.named(id, element) {
            Ok(Named { token, name: Some(name) }) => (token, format!("Set {name} in {app}")),
            Ok(Named { token, name: None }) => (token, format!("Set a value in {app}")),
            Err(why) => return Answer::failed(format!("Couldn't set a value in {app}"), why),
        };
        match self.driver.set_value(window, &token, value).await {
            Ok(()) => Answer::done(&summary, format!("{summary}.")),
            Err(e) => Answer::failed(format!("Couldn't set a value in {app}"), e.to_string()),
        }
    }

    async fn scroll(&mut self, id: WindowId, direction: ScrollDirection, at: Option<Element>) -> Answer {
        let (window, app) = match self.window(id).await {
            Ok(found) => found,
            Err(answer) => return answer,
        };
        let way = match direction {
            ScrollDirection::Up => cua_driver_contract::ScrollDirection::Up,
            ScrollDirection::Down => cua_driver_contract::ScrollDirection::Down,
            ScrollDirection::Left => cua_driver_contract::ScrollDirection::Left,
            ScrollDirection::Right => cua_driver_contract::ScrollDirection::Right,
        };
        let failed = format!("Couldn't scroll in {app}");
        let at = match at {
            Some(element) => match self.named(id, element) {
                Ok(named) => At::Element(named.token),
                Err(why) => return Answer::failed(failed, why),
            },
            // A point is in a screenshot's pixels, so the window's middle needs one.
            None => match self.driver.screenshot(window).await {
                Ok(shot) => At::Point { x: f64::from(shot.width) / 2.0, y: f64::from(shot.height) / 2.0 },
                Err(e) => return Answer::failed(failed, e.to_string()),
            },
        };
        let summary = format!("Scrolled {} in {app}", way.as_str());
        match self.driver.scroll(window, way, at).await {
            Ok(()) => Answer::done(&summary, format!("{summary}.")),
            Err(e) => Answer::failed(failed, e.to_string()),
        }
    }

    async fn choose_menu_item(&mut self, id: WindowId, path: &[String]) -> Answer {
        let (window, app) = match self.window(id).await {
            Ok(found) => found,
            Err(answer) => return answer,
        };
        let item = path.join(" > ");
        let summary = format!("Chose {item} in {app}");
        match self.driver.choose_menu_item(window, path).await {
            // The app may not do what the item says while it's behind others, as Edit > Select All didn't in TextEdit.
            Ok(()) => Answer::done(&summary, format!("{summary}. Read the window to see whether it took effect.")),
            Err(e) => Answer::failed(format!("Couldn't choose {item} in {app}"), e.to_string()),
        }
    }

    async fn screenshot(&mut self, id: WindowId) -> Answer {
        let (window, app) = match self.window(id).await {
            Ok(found) => found,
            Err(answer) => return answer,
        };
        let shot = match self.driver.screenshot(window).await {
            Ok(shot) => shot,
            Err(e) => return Answer::failed(format!("Couldn't take a screenshot of {app}"), e.to_string()),
        };
        let title = shot.title.filter(|title| !title.is_empty()).unwrap_or_else(|| format!("window {}", id.0));
        let (width, height) = (shot.width, shot.height);
        Answer {
            text: format!(
                "{title} in {app}, {width} by {height} pixels. A point to click is in these pixels, from the top left."
            ),
            image: Some(Png(shot.png)),
            summary: format!("Took a screenshot of {title} in {app}"),
            failed: false,
        }
    }
}

fn listed(windows: &[WindowInfo]) -> String {
    let mut text = String::new();
    for window in windows {
        let title = if window.title.is_empty() { "untitled".to_owned() } else { format!("\"{}\"", window.title) };
        let (width, height) = (window.bounds.width, window.bounds.height);
        _ = writeln!(text, "- window {}: {title}, {width:.0} by {height:.0}", window.window_id);
    }
    text
}

/// A key and the modifiers held for it, from such as `return`, `cmd+shift+s`, or `cmd++` for the plus key.
fn chord(keys: &str) -> (&str, Vec<String>) {
    let (modifiers, key) = match keys.strip_suffix("++") {
        Some(modifiers) => (modifiers, "+"),
        None => keys.rsplit_once('+').filter(|(_, key)| !key.is_empty()).unwrap_or(("", keys)),
    };
    (key, modifiers.split('+').filter(|modifier| !modifier.is_empty()).map(str::to_owned).collect())
}

#[cfg(test)]
mod tests {
    use super::chord;

    #[test]
    fn a_key_is_read_with_the_modifiers_before_it() {
        assert_eq!(chord("return"), ("return", vec![]));
        assert_eq!(chord("cmd+shift+s"), ("s", vec!["cmd".to_owned(), "shift".to_owned()]));
        assert_eq!(chord("+"), ("+", vec![]));
        assert_eq!(chord("cmd++"), ("+", vec!["cmd".to_owned()]));
    }
}
