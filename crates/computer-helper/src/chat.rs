//! The chat a helper serves: what it opened, and the windows and elements it has seen.

use std::collections::HashMap;
use std::io;

use computer::{Action, Answer, Element, Started, WindowId, read_line, write_line};
use tokio::io::{AsyncBufRead, AsyncWrite};

use crate::driver::{AppWindow, Driver, Named, Opened, Window};
use crate::screen::Screen;

/// Says whether it can use apps through `driver`, or why not, then answers each action written on `input`, until
/// `input` closes.
pub(crate) async fn serve<D: Driver>(
    driver: Result<D, String>,
    mut input: impl AsyncBufRead + Unpin,
    mut output: impl AsyncWrite + Unpin,
) -> io::Result<()> {
    let mut chat = match Chat::start(driver).await {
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

pub(crate) struct Chat<D> {
    pub(crate) driver: D,
    screen: Screen,
    /// Every app this helper opened. It acts in no other, so it never acts in one the person has open.
    pub(crate) opened: Vec<Opened>,
    /// The app each window seen so far is in, by its process.
    windows: HashMap<WindowId, u32>,
    /// What each element's number named in each window's last read.
    pub(crate) elements: HashMap<WindowId, HashMap<Element, Named>>,
}

impl<D: Driver> Chat<D> {
    async fn start(driver: Result<D, String>) -> Result<Self, String> {
        let driver = driver?;
        let screen = Screen::make(&driver).await?;
        Ok(Self { driver, screen, opened: Vec::new(), windows: HashMap::new(), elements: HashMap::new() })
    }

    /// What the element's number named in the window's last read.
    pub(crate) fn named(&self, id: WindowId, element: Element) -> Result<Named, String> {
        let named = self.elements.get(&id).and_then(|elements| elements.get(&element));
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
        Ok((Window { pid: opened.pid, id }, opened.name))
    }

    /// Lists the app's windows, notes each one's app, and on a Mac moves any that isn't on the chat's display onto it.
    pub(crate) async fn settle(&mut self, opened: &Opened) -> Result<Vec<AppWindow>, D::Error> {
        let mut windows = self.driver.windows(opened.pid).await?;
        for window in &windows {
            self.windows.insert(window.id, opened.pid);
        }
        self.screen.hold(&self.driver, opened.pid, &mut windows).await;
        Ok(windows)
    }
}
