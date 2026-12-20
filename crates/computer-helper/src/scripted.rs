//! Apps that exist only in this process, which a test runs the helper with in place of Cua's driver, so the helper runs
//! as it ships on any system. Each app opened has one window, holding a text area with the paths of the files it was
//! opened with, then whatever's typed into it, and an OK button. A few names stand for what a test needs of a helper:
//!
//! - **Opening `exit`** exits the process without answering, as a helper that crashed would, so it's only for the
//!   stand-in, which serves in a separate process.
//! - **Opening `hang`** answers nothing from then on, as a helper held up by an app would.
//! - **Opening `held` and a folder,** such as `held /tmp/first`, makes `asked` in the folder, and opens once the test
//!   makes `answer` there, so a test can hold an action under way.
//!
//! A read lists every element, whatever it's asked to find.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::future::ready;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use computer::{Element, ScrollDirection, WindowId};
use parking_lot::Mutex;
use tokio::io::{AsyncBufRead, AsyncWrite};

use crate::driver::{AppWindow, At, Driver, Frame, Named, Opened, Read, Screenshot, Window};

/// Past what a test waits for, so an action held that's never let go fails rather than holding the test up.
const HELD_AT_MOST: Duration = Duration::from_secs(60);

/// Each app's window, in pixels, as large as its screenshots.
const SIZE: (u32, u32) = (800, 600);

/// The first app's process number, which names it and nothing else, since a pretend app has no process.
const FIRST_PID: u32 = 900_000;

/// The bytes every PNG starts with, in base64.
const PNG_SIGNATURE: &str = "iVBORw0KGgo=";

/// Serves as the product's helper does, with pretend apps, or says it can't use apps, saying `refused`.
pub async fn serve(
    refused: Option<String>,
    input: impl AsyncBufRead + Unpin,
    output: impl AsyncWrite + Unpin,
) -> io::Result<()> {
    let driver = refused.map_or_else(|| Ok(Scripted::default()), Err);
    crate::chat::serve(driver, input, output).await
}

#[derive(Default)]
pub(crate) struct Scripted {
    apps: Mutex<Vec<App>>,
}

struct App {
    pid: u32,
    window: PretendWindow,
}

struct PretendWindow {
    id: WindowId,
    title: String,
    /// Where the app put it, on the person's screen, until the helper moves it.
    frame: Frame,
    text: String,
}

/// An element of a window, as a read lists it.
struct Row {
    number: u64,
    role: &'static str,
    name: Option<&'static str>,
    value: Option<String>,
}

impl PretendWindow {
    fn rows(&self) -> [Row; 2] {
        [
            Row { number: 1, role: "AXTextArea", name: None, value: Some(self.text.clone()) },
            Row { number: 2, role: "AXButton", name: Some("OK"), value: None },
        ]
    }

    fn token(&self, number: u64) -> String {
        format!("{}/{number}", self.id.0)
    }

    /// A click or scroll lands on an element by the token a read gave it, or on a point in the window's screenshot.
    fn reaches(&self, at: &At) -> Result<(), String> {
        let (width, height) = (f64::from(SIZE.0), f64::from(SIZE.1));
        match at {
            At::Element(token) if self.rows().iter().any(|row| self.token(row.number) == *token) => Ok(()),
            At::Element(token) => Err(format!("{token} isn't an element of window {}", self.id.0)),
            At::Point { x, y } if (0.0..width).contains(x) && (0.0..height).contains(y) => Ok(()),
            At::Point { x, y } => Err(format!("({x}, {y}) is outside the window's {width} by {height} pixels")),
        }
    }
}

impl Scripted {
    fn in_window<T>(
        &self,
        window: Window,
        then: impl FnOnce(&mut PretendWindow) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut apps = self.apps.lock();
        let app = apps.iter_mut().find(|app| app.pid == window.pid && app.window.id == window.id);
        app.map(|app| &mut app.window).ok_or_else(|| format!("There's no window {}", window.id.0)).and_then(then)
    }
}

impl Driver for Scripted {
    type Error = String;

    async fn open(&self, app: &str, files: &[PathBuf]) -> Result<Opened, String> {
        match app {
            "exit" => std::process::exit(1),
            "hang" => return std::future::pending().await,
            _ => {}
        }
        if let Some(folder) = app.strip_prefix("held ") {
            held(Path::new(folder)).await?;
        }
        let mut apps = self.apps.lock();
        let (pid, id) =
            apps.last().map_or((FIRST_PID, WindowId(1)), |last| (last.pid + 1, WindowId(last.window.id.0 + 1)));
        let title = (files.first().and_then(|file| file.file_name()))
            .map_or_else(|| "Untitled".to_owned(), |name| name.to_string_lossy().into_owned());
        let text = files.iter().map(|file| file.display().to_string()).collect::<Vec<_>>().join("\n");
        let (width, height) = (f64::from(SIZE.0), f64::from(SIZE.1));
        let frame = Frame { x: 0.0, y: 0.0, width, height };
        apps.push(App { pid, window: PretendWindow { id, title, frame, text } });
        Ok(Opened { pid, name: app.to_owned(), started: None })
    }

    fn is_running(&self, app: &Opened) -> bool {
        self.apps.lock().iter().any(|running| running.pid == app.pid)
    }

    fn windows(&self, pid: u32) -> impl Future<Output = Result<Vec<AppWindow>, String>> {
        let apps = self.apps.lock();
        let app = apps.iter().find(|app| app.pid == pid).ok_or_else(|| format!("There's no app {pid}"));
        ready(
            app.map(|app| {
                vec![AppWindow { id: app.window.id, title: app.window.title.clone(), frame: app.window.frame }]
            }),
        )
    }

    fn read(&self, window: Window, _find: Option<&str>) -> impl Future<Output = Result<Read, String>> {
        ready(self.in_window(window, |window| {
            let rows = window.rows();
            let mut tree = format!("- [0] AXWindow \"{}\"\n", window.title);
            for row in &rows {
                let name = row.name.map_or_else(String::new, |name| format!(" \"{name}\""));
                let value = row.value.as_ref().map_or_else(String::new, |value| format!(" = {value:?}"));
                _ = writeln!(tree, "  - [{}] {}{name}{value}", row.number, row.role);
            }
            let named = |row: &Row| Named { token: window.token(row.number), name: row.name.map(str::to_owned) };
            let elements = rows.iter().map(|row| (Element(row.number), named(row))).collect::<HashMap<_, _>>();
            Ok(Read { title: Some(window.title.clone()), tree, elements })
        }))
    }

    fn screenshot(&self, window: Window) -> impl Future<Output = Result<Screenshot, String>> {
        ready(self.in_window(window, |window| {
            Ok(Screenshot {
                png: PNG_SIGNATURE.to_owned(),
                width: SIZE.0,
                height: SIZE.1,
                title: Some(window.title.clone()),
            })
        }))
    }

    fn click(&self, window: Window, at: At) -> impl Future<Output = Result<(), String>> {
        ready(self.in_window(window, |window| window.reaches(&at)))
    }

    fn type_text(&self, window: Window, text: &str) -> impl Future<Output = Result<(), String>> {
        ready(self.in_window(window, |window| {
            window.text.push_str(text);
            Ok(())
        }))
    }

    fn press_key(
        &self,
        window: Window,
        _key: &str,
        _modifiers: Vec<String>,
    ) -> impl Future<Output = Result<(), String>> {
        ready(self.in_window(window, |_| Ok(())))
    }

    fn set_value(&self, window: Window, token: &str, value: &str) -> impl Future<Output = Result<(), String>> {
        ready(self.in_window(window, |window| {
            if token != window.token(1) {
                return Err(format!("{token} has no value to set"));
            }
            value.clone_into(&mut window.text);
            Ok(())
        }))
    }

    fn scroll(&self, window: Window, _direction: ScrollDirection, at: At) -> impl Future<Output = Result<(), String>> {
        ready(self.in_window(window, |window| window.reaches(&at)))
    }

    fn choose_menu_item(&self, window: Window, _path: &[String]) -> impl Future<Output = Result<(), String>> {
        ready(self.in_window(window, |_| Ok(())))
    }

    #[cfg(target_os = "macos")]
    fn has_accessibility(&self) -> impl Future<Output = Result<bool, String>> {
        ready(Ok(true))
    }

    /// Beside the person's screen, which the apps open on.
    #[cfg(target_os = "macos")]
    fn make_display(&self, _name: &str, width: u32, height: u32) -> impl Future<Output = Result<Frame, String>> {
        ready(Ok(Frame { x: f64::from(SIZE.0) * 2.0, y: 0.0, width: f64::from(width), height: f64::from(height) }))
    }

    #[cfg(target_os = "macos")]
    fn move_window(&self, window: Window, to: Frame) -> impl Future<Output = Result<(), String>> {
        ready(self.in_window(window, |window| {
            window.frame = to;
            Ok(())
        }))
    }

    fn end(self) {}
}

pub async fn held(folder: &Path) -> Result<(), String> {
    std::fs::write(folder.join("asked"), "").map_err(|e| format!("Couldn't say it was asked: {e}"))?;
    let answer = folder.join("answer");
    if waiting::task::up_to(HELD_AT_MOST, || answer.exists()).await {
        Ok(())
    } else {
        Err(format!("The test didn't say to answer within {HELD_AT_MOST:?}"))
    }
}
