//! The chat a helper serves: what it opened, the windows and elements it has seen, and each action it takes in them.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io;
use std::path::PathBuf;

use computer::{Action, Answer, Element, Started, WindowId, read_line, write_line};
use cua_driver_contract::WindowInfo;
use tokio::io::{AsyncBufRead, AsyncWrite};

use crate::driver::{Driver, Opened, Window};
use crate::screen::Screen;

/// Says whether it can use apps, then answers each action written on `input`, until `input` closes.
pub async fn serve(mut input: impl AsyncBufRead + Unpin, mut output: impl AsyncWrite + Unpin) -> io::Result<()> {
    let mut chat = match Chat::start().await {
        Ok(chat) => chat,
        Err(why) => return write_line(&mut output, &Started::Failed { why }).await,
    };
    write_line(&mut output, &Started::Ready).await?;
    while let Some(action) = read_line::<Action>(&mut input).await? {
        let answer = match action {
            Ok(action) => chat.act(action).await,
            Err(e) => Answer::failed("Couldn't read what to do", format!("The chat's helper couldn't read it: {e}")),
        };
        write_line(&mut output, &answer).await?;
    }
    chat.driver.end();
    Ok(())
}

struct Chat {
    driver: Driver,
    screen: Screen,
    /// Every app this helper opened. It acts in no other, so it never acts in one the person has open.
    opened: Vec<Opened>,
    /// The app each window seen so far is in, by its process.
    windows: HashMap<WindowId, u32>,
    /// What each element's number named in each window's last read.
    elements: HashMap<WindowId, HashMap<u64, Named>>,
}

/// An element as a read found it.
struct Named {
    /// What Cua acts on it by, until the window's next read.
    token: String,
    /// What a person would call it, such as a button's title.
    name: Option<String>,
}

impl Chat {
    async fn start() -> Result<Self, String> {
        let driver =
            Driver::start().map_err(|e| format!("Roundhouse couldn't start what it uses apps through: {e}"))?;
        let screen = Screen::make(&driver).await?;
        Ok(Self { driver, screen, opened: Vec::new(), windows: HashMap::new(), elements: HashMap::new() })
    }

    async fn act(&mut self, action: Action) -> Answer {
        self.opened.retain(Opened::is_running);
        match action {
            Action::Open { app, files } => self.open(&app, &files).await,
            Action::Windows { app } => self.list(app.as_deref()).await,
            Action::Read { window, find } => self.read(window, find.as_deref()).await,
            Action::Type { window, text, into } => self.type_text(window, &text, into).await,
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
            Ok(windows) if windows.is_empty() => Answer {
                text: format!("{summary}, which has no window yet. List its windows once it has one."),
                summary,
                failed: false,
            },
            Ok(windows) => {
                Answer { text: format!("{summary}, with these windows:\n{}", listed(&windows)), summary, failed: false }
            }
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
        Answer { text, summary, failed: false }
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
        Answer {
            text: format!("{title} in {app}, each element with its number in brackets:\n{tree}"),
            summary: format!("Read {title} in {app}"),
            failed: false,
        }
    }

    async fn type_text(&mut self, id: WindowId, text: &str, into: Option<Element>) -> Answer {
        let (window, app) = match self.window(id).await {
            Ok(found) => found,
            Err(answer) => return answer,
        };
        let mut place = app.clone();
        if let Some(element) = into {
            let Some(named) = self.elements.get(&id).and_then(|elements| elements.get(&element.0)) else {
                return Answer::failed(
                    format!("Couldn't type in {app}"),
                    format!(
                        "[{}] isn't in the window's last read. Read it again for its elements' numbers.",
                        element.0
                    ),
                );
            };
            if let Some(name) = &named.name {
                place = format!("{name} in {app}");
            }
            if let Err(e) = self.driver.click(window, &named.token).await {
                return Answer::failed(format!("Couldn't type in {place}"), e.to_string());
            }
        }
        let summary = format!("Typed in {place}");
        match self.driver.type_text(window, text).await {
            Ok(()) => Answer { text: format!("{summary}."), summary, failed: false },
            Err(e) => Answer::failed(format!("Couldn't type in {place}"), e.to_string()),
        }
    }

    /// The window, and the name of its app, which this helper has to have opened.
    async fn window(&mut self, id: WindowId) -> Result<(Window, String), Answer> {
        if !self.windows.contains_key(&id) {
            // A window the app opened since its windows were last listed.
            for opened in self.opened.clone() {
                let _ = self.settle(&opened).await;
            }
        }
        let found = self.windows.get(&id).and_then(|pid| self.opened.iter().find(|opened| opened.pid == *pid));
        let Some(opened) = found.cloned() else {
            return Err(Answer::failed(
                format!("Couldn't find window {}", id.0),
                format!("Window {} isn't one of the apps this chat opened. List their windows for theirs.", id.0),
            ));
        };
        // So one the app opened since is on the chat's display before anything is done in it.
        let _ = self.settle(&opened).await;
        Ok((Window { pid: opened.pid, id: id.0 }, opened.name))
    }

    /// Lists the app's windows, notes each one's app, and on a Mac moves any that isn't on the chat's display onto it.
    async fn settle(&mut self, opened: &Opened) -> Result<Vec<WindowInfo>, crate::driver::Error> {
        let mut windows = self.driver.windows(opened.pid).await?;
        windows.retain(is_acted_in);
        for window in &windows {
            self.windows.insert(WindowId(window.window_id), opened.pid);
        }
        self.screen.hold(&self.driver, opened.pid, &mut windows).await?;
        Ok(windows)
    }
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

fn listed(windows: &[WindowInfo]) -> String {
    let mut text = String::new();
    for window in windows {
        let title = if window.title.is_empty() { "untitled".to_owned() } else { format!("\"{}\"", window.title) };
        let (width, height) = (window.bounds.width, window.bounds.height);
        _ = writeln!(text, "- window {}: {title}, {width:.0} by {height:.0}", window.window_id);
    }
    text
}
