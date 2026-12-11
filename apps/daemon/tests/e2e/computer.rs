#![cfg(test)]

//! A chat's helper, as `roundhoused` runs one. Using apps needs Accessibility for the program that runs the tests, and
//! each helper shows a display on the person's screen while it runs, so these are run by hand:
//! `cargo test -p daemon --test e2e computer -- --ignored`.

use std::process::Command;

use computer::{Action, Answer, Helper, Limits, WindowId};
use process::testing::WholeEnvironment;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "opens TextEdit on two displays, which needs Accessibility"]
async fn two_chats_type_in_their_own_documents_side_by_side() {
    let dir = tempfile::tempdir().unwrap();
    let texts = ["Typed by the first chat", "Typed by the second chat"];
    let names = ["first.txt", "second.txt"];
    let files = names.map(|name| dir.path().join(name));
    for file in &files {
        std::fs::write(file, "").unwrap();
    }
    let helper = || {
        let mut command =
            WholeEnvironment::for_a_test(&dir.path().join("home")).command(env!("CARGO_BIN_EXE_roundhoused"));
        command.arg(computer::HELPER_MODE);
        Helper::start(command, Limits::PRODUCT, None)
    };
    let (first, second) = tokio::join!(helper(), helper());
    let helpers = [first.unwrap(), second.unwrap()];
    let mut quits = Quits(Vec::new());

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

fn textedits() -> Vec<u32> {
    let listed = Command::new("pgrep").args(["-x", "TextEdit"]).output().unwrap();
    String::from_utf8_lossy(&listed.stdout).lines().map(|pid| pid.parse().unwrap()).collect()
}

/// Ends each TextEdit the test opened, which a chat's helper leaves open, and which has a document it hasn't saved, so
/// it would otherwise ask: each that started while the test was opening them, so not one the person opened since.
struct Quits(Vec<u32>);

impl Quits {
    async fn open<T>(&mut self, opening: impl Future<Output = T>) -> T {
        let before = textedits();
        let opened = opening.await;
        self.0.extend(textedits().into_iter().filter(|pid| !before.contains(pid)));
        opened
    }
}

impl Drop for Quits {
    fn drop(&mut self) {
        for pid in &self.0 {
            let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
        }
    }
}
