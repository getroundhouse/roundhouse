//! The chat a helper serves: what it opened, and the windows and elements it has seen.

use std::collections::HashMap;
use std::io;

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

pub(crate) struct Chat {
    pub(crate) driver: Driver,
    screen: Screen,
    /// Every app this helper opened. It acts in no other, so it never acts in one the person has open.
    pub(crate) opened: Vec<Opened>,
    /// The app each window seen so far is in, by its process.
    windows: HashMap<WindowId, u32>,
    /// What each element's number named in each window's last read.
    pub(crate) elements: HashMap<WindowId, HashMap<u64, Named>>,
}

/// An element as a read found it.
#[derive(Clone)]
pub(crate) struct Named {
    /// What Cua acts on it by, until the window's next read.
    pub(crate) token: String,
    /// What a person would call it, such as a button's title.
    pub(crate) name: Option<String>,
}

impl Chat {
    async fn start() -> Result<Self, String> {
        let driver =
            Driver::start().map_err(|e| format!("Roundhouse couldn't start what it uses apps through: {e}"))?;
        let screen = Screen::make(&driver).await?;
        Ok(Self { driver, screen, opened: Vec::new(), windows: HashMap::new(), elements: HashMap::new() })
    }

    /// What the element's number named in the window's last read.
    pub(crate) fn named(&self, id: WindowId, element: Element) -> Result<Named, String> {
        let named = self.elements.get(&id).and_then(|elements| elements.get(&element.0));
        named.cloned().ok_or_else(|| {
            format!("[{}] isn't in the window's last read. Read it again for its elements' numbers.", element.0)
        })
    }

    /// The window, and the name of its app, which this helper has to have opened.
    pub(crate) async fn window(&mut self, id: WindowId) -> Result<(Window, String), Answer> {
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
    pub(crate) async fn settle(&mut self, opened: &Opened) -> Result<Vec<WindowInfo>, crate::driver::Error> {
        let mut windows = self.driver.windows(opened.pid).await?;
        windows.retain(is_acted_in);
        for window in &windows {
            self.windows.insert(WindowId(window.window_id), opened.pid);
        }
        self.screen.hold(&self.driver, opened.pid, &mut windows).await;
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
