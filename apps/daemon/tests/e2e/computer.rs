#![cfg(test)]

//! A chat's helper, as the worker runs one. Using apps needs Accessibility for the program that runs the tests, and
//! each helper shows a display on the person's screen while it runs, so these are ignored. CI's `macos` job runs them
//! when what they check changes, as `third_party/README.md` says, and by hand with
//! `cargo test -p daemon --test e2e computer -- --ignored`.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use computer::{Action, Answer, Element, Helper, Limits, ScrollDirection, Spot, WindowId};
use process::testing::WholeEnvironment;

/// The apps these tests open, each of which [`Quits`] ends.
const APPS: [&str; 2] = ["TextEdit", "Calculator"];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "opens TextEdit on two displays, which needs Accessibility"]
async fn two_chats_type_in_their_own_documents_side_by_side() {
    let dir = tempfile::tempdir().unwrap();
    let texts = ["Typed by the first chat", "Typed by the second chat"];
    let names = ["first.txt", "second.txt"];
    let files = names.map(|name| document(dir.path(), name, ""));
    let mut quits = Quits::start().await;
    let (first, second) = tokio::join!(helper(dir.path()), helper(dir.path()));
    let helpers = [first, second];

    let opening =
        each_at_once(&helpers, |i| Action::Open { app: "TextEdit".to_owned(), files: vec![files[i].clone()] });
    let opened = quits.open(opening).await.map(Result::unwrap);
    let windows = [0, 1].map(|i| window_titled(&opened[i], names[i]));
    let crossed = each_at_once(&helpers, |i| Action::Read { window: windows[1 - i], find: None }).await;
    let typed =
        each_at_once(&helpers, |i| Action::Type { window: windows[i], text: texts[i].to_owned(), into: None }).await;
    let read = each_at_once(&helpers, |i| Action::Read { window: windows[i], find: None }).await;

    for typed in typed {
        let typed = typed.unwrap();
        assert!(!typed.failed, "{}", typed.text);
    }
    for crossed in crossed {
        let crossed = crossed.unwrap();
        assert!(crossed.failed, "a chat read the other's window: {}", crossed.text);
    }
    let [first, second] = read.map(|read| read.unwrap().text);
    assert!(first.contains(texts[0]) && !first.contains(texts[1]), "the first chat's document reads {first}");
    assert!(second.contains(texts[1]) && !second.contains(texts[0]), "the second chat's document reads {second}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "opens Calculator on a display, which needs Accessibility"]
async fn a_chat_clicks_an_apps_buttons() {
    let dir = tempfile::tempdir().unwrap();
    let mut quits = Quits::start().await;
    let helper = helper(dir.path()).await;
    let opening = done(&helper, Action::Open { app: "Calculator".to_owned(), files: vec![] });
    let window = window_titled(&quits.open(opening).await, "Calculator");
    let read = read_holding(&helper, window, "id=Equals").await;

    for button in ["id=Seven", "id=Add", "id=Three", "id=Equals"] {
        done(&helper, Action::Click { window, at: Spot::Element(element(&read, button)) }).await;
    }

    let read = done(&helper, Action::Read { window, find: None }).await;
    assert!(read.text.contains(r#"AXStaticText = "10""#), "Calculator reads {}", read.text);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "opens TextEdit on a display, which needs Accessibility"]
async fn a_chat_presses_keys_and_chooses_menu_items() {
    let dir = tempfile::tempdir().unwrap();
    let file = document(dir.path(), "empty.txt", "");
    let mut quits = Quits::start().await;
    let helper = helper(dir.path()).await;
    let opening = done(&helper, Action::Open { app: "TextEdit".to_owned(), files: vec![file] });
    let window = window_titled(&quits.open(opening).await, "empty.txt");
    let typed = |text: &str| Action::Type { window, text: text.to_owned(), into: None };

    done(&helper, typed("One")).await;
    done(&helper, Action::PressKey { window, key: "return".to_owned() }).await;
    done(&helper, typed("Two")).await;
    let lines = done(&helper, Action::Read { window, find: None }).await;
    done(&helper, Action::PressKey { window, key: "cmd+a".to_owned() }).await;
    done(&helper, typed("Selected by keys")).await;
    let by_keys = done(&helper, Action::Read { window, find: None }).await;
    // An item whose title doesn't change with the document, since an app's menus in the background may show the
    // titles they had when they were last open, such as Make Plain Text for a plain document.
    let path = vec!["Format".to_owned(), "Prevent Editing".to_owned()];
    done(&helper, Action::ChooseMenuItem { window, path }).await;
    let locked = helper.act(typed("Typed once it couldn't be edited")).await.unwrap();
    let by_menu = done(&helper, Action::Read { window, find: None }).await;

    assert!(lines.text.contains("AXTextArea = \"One\nTwo\""), "TextEdit read {}", lines.text);
    let told_of_menus =
        lines.text.contains("(menus closed: their items aren't read") && !lines.text.contains("invoke_menu");
    assert!(told_of_menus, "a read says how to choose a menu item by a tool no agent has: {}", lines.text);
    assert!(by_keys.text.contains(r#"AXTextArea = "Selected by keys""#), "TextEdit read {}", by_keys.text);
    assert!(locked.failed, "typing after Prevent Editing answered {}", locked.text);
    assert!(by_menu.text.contains(r#"AXTextArea = "Selected by keys""#), "TextEdit read {}", by_menu.text);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "opens TextEdit on a display, which needs Accessibility"]
async fn a_chat_scrolls_clicks_what_it_sees_and_sets_text() {
    let dir = tempfile::tempdir().unwrap();
    let lines = (1..=200).map(|n| format!("Line {n}")).collect::<Vec<_>>().join("\n");
    let file = document(dir.path(), "long.txt", &lines);
    let mut quits = Quits::start().await;
    let helper = helper(dir.path()).await;
    let opening = done(&helper, Action::Open { app: "TextEdit".to_owned(), files: vec![file] });
    let window = window_titled(&quits.open(opening).await, "long.txt");
    let area = element(&read_holding(&helper, window, "AXTextArea").await, "AXTextArea");

    let shot = done(&helper, Action::Screenshot { window }).await;
    // The start of the first line in view, just below the title bar, in the screenshot's pixels.
    let first_in_view = Spot::Point { x: 5.0, y: 40.0 };
    let mark = async |mark: &str| {
        done(&helper, Action::Click { window, at: first_in_view }).await;
        done(&helper, Action::Type { window, text: mark.to_owned(), into: None }).await;
    };
    mark("TOP ").await;
    done(&helper, Action::Scroll { window, direction: ScrollDirection::Down, at: None }).await;
    mark("DOWN ").await;
    done(&helper, Action::Scroll { window, direction: ScrollDirection::Up, at: Some(area) }).await;
    mark("UP ").await;
    let marked = done(&helper, Action::Read { window, find: None }).await;
    done(&helper, Action::SetValue { window, element: area, value: "Set by the chat".to_owned() }).await;
    let read = done(&helper, Action::Read { window, find: None }).await;

    let line = |mark: &str| {
        let found = marked.text.lines().find_map(|line| line.split_once(mark)?.1.strip_prefix("Line ")?.parse().ok());
        found.unwrap_or_else(|| panic!("no {mark}in {}", marked.text))
    };
    let (top, down, up): (u32, u32, u32) = (line("TOP "), line("DOWN "), line("UP "));
    assert!(shot.image.is_some_and(|png| png.0.starts_with(PNG_SIGNATURE)), "the screenshot isn't a PNG");
    assert!(top == 1 && down > top && up < down, "marked lines {top}, {down} and {up}");
    assert!(read.text.contains(r#"AXTextArea = "Set by the chat""#), "TextEdit read {}", read.text);
}

/// The first bytes of every PNG, in base64.
const PNG_SIGNATURE: &str = "iVBORw0KGgo";

/// A chat's helper, as a worker starts one.
async fn helper(dir: &Path) -> Helper {
    let mut command =
        WholeEnvironment::for_a_test(&dir.join("home")).command(env!("CARGO_BIN_FILE_WORKER_BINARY_roundhouse-worker"));
    command.arg(computer::HELPER_MODE);
    Helper::start(command, Limits::PRODUCT, None).await.unwrap()
}

fn document(dir: &Path, name: &str, text: &str) -> std::path::PathBuf {
    let file = dir.join(name);
    std::fs::write(&file, text).unwrap();
    file
}

/// The helper's answer, which has to say it did it.
async fn done(helper: &Helper, action: Action) -> Answer {
    let answer = helper.act(action.clone()).await.unwrap();
    assert!(!answer.failed, "{action:?} failed: {}", answer.text);
    answer
}

/// The window's read once it holds `holding`, since an app can list a window before its elements can be read.
async fn read_holding(helper: &Helper, window: WindowId, holding: &str) -> Answer {
    waiting::task::until_ok_async(Duration::from_secs(10), || async move {
        let read = done(helper, Action::Read { window, find: None }).await;
        if read.text.contains(holding) { Ok(read) } else { Err(format!("no {holding} in {}", read.text)) }
    })
    .await
}

/// Asks each helper its action at once.
async fn each_at_once(
    helpers: &[Helper; 2],
    action: impl Fn(usize) -> Action,
) -> [Result<Answer, computer::Failed>; 2] {
    let (first, second) = tokio::join!(helpers[0].act(action(0)), helpers[1].act(action(1)));
    [first, second]
}

/// The window titled `title` that an answer to opening an app lists, which may also list windows the app reopened.
fn window_titled(answer: &Answer, title: &str) -> WindowId {
    assert!(!answer.failed, "{}", answer.text);
    let titled = format!(": \"{title}\",");
    let listed = answer.text.lines().find_map(|line| line.strip_prefix("- window ")?.split_once(&titled));
    let (window, _) = listed.unwrap_or_else(|| panic!("no window titled {title} in {}", answer.text));
    WindowId(window.parse().unwrap())
}

/// The number a read shows as `[n]` on the first line that holds `holding`.
fn element(read: &Answer, holding: &str) -> Element {
    let line = (read.text.lines().find(|line| line.contains(holding)))
        .unwrap_or_else(|| panic!("no line holds {holding} in {}", read.text));
    let number = line.split_once('[').and_then(|(_, rest)| rest.split_once(']')).map(|(number, _)| number);
    Element(number.unwrap_or_else(|| panic!("{line} has no number")).parse().unwrap())
}

/// Takes this test's turn, across the processes a test runner may run them in, and ends each app in [`APPS`] the test
/// opened, which a chat's helper leaves open, and which may have a document it hasn't saved, so would otherwise ask:
/// each that started while the test was opening one, so not one the person opened meanwhile.
struct Quits {
    opened: Vec<u32>,
    _turn: std::fs::File,
}

impl Quits {
    async fn start() -> Self {
        let turns = Path::new(env!("CARGO_TARGET_TMPDIR")).join("computer-hand-tests.lock");
        let turn = tokio::task::spawn_blocking(move || {
            let file = std::fs::File::create(turns)?;
            file.lock()?;
            std::io::Result::Ok(file)
        });
        Self { opened: Vec::new(), _turn: turn.await.unwrap().unwrap() }
    }

    async fn open<T>(&mut self, opening: impl Future<Output = T>) -> T {
        let before = running();
        let opened = opening.await;
        self.opened.extend(running().into_iter().filter(|pid| !before.contains(pid)));
        opened
    }
}

impl Drop for Quits {
    fn drop(&mut self) {
        for pid in &self.opened {
            let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
        }
    }
}

fn running() -> Vec<u32> {
    let listed = APPS.map(|app| Command::new("pgrep").args(["-x", app]).output().unwrap());
    (listed.iter())
        .flat_map(|listed| {
            String::from_utf8_lossy(&listed.stdout).lines().map(|pid| pid.parse().unwrap()).collect::<Vec<_>>()
        })
        .collect()
}
