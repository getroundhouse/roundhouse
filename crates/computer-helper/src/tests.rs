//! The helper as it ships, given lines as a worker writes them, with pretend apps in place of Cua's driver.

use std::path::PathBuf;

use computer::{Action, Answer, Element, ScrollDirection, Spot, Started, WindowId, read_line, write_line};
use tokio::io::{BufReader, DuplexStream};

/// A helper serving in this process, which a test talks to as a worker does.
struct Helper {
    input: DuplexStream,
    output: BufReader<DuplexStream>,
}

impl Helper {
    async fn ready() -> Self {
        let (input, given) = tokio::io::duplex(1 << 16);
        let (says, output) = tokio::io::duplex(1 << 16);
        tokio::spawn(crate::scripted::serve(None, BufReader::new(given), says));
        let mut output = BufReader::new(output);
        let started = read_line::<Started>(&mut output).await.unwrap().unwrap().unwrap();
        assert!(matches!(started, Started::Ready), "{started:?}");
        Self { input, output }
    }

    async fn act(&mut self, action: Action) -> Answer {
        write_line(&mut self.input, &action).await.unwrap();
        read_line(&mut self.output).await.unwrap().expect("an answer").unwrap()
    }

    async fn said(&mut self, line: &str) -> Answer {
        tokio::io::AsyncWriteExt::write_all(&mut self.input, format!("{line}\n").as_bytes()).await.unwrap();
        read_line(&mut self.output).await.unwrap().expect("an answer").unwrap()
    }
}

const WINDOW: WindowId = WindowId(1);

fn read() -> Action {
    Action::Read { window: WINDOW, find: None }
}

/// An element is acted on by the number the window's last read gave it, and its name says what was done. A scroll at no
/// element is at the middle of the window's screenshot.
#[tokio::test]
async fn an_app_opened_is_read_and_acted_in_by_the_numbers_its_read_gave() {
    let mut helper = Helper::ready().await;

    let opened = helper.act(Action::Open { app: "TextEdit".to_owned(), files: vec![PathBuf::from("/a/notes.txt")] });
    let opened = opened.await;
    let first = helper.act(read()).await;
    let set = helper.act(Action::SetValue { window: WINDOW, element: Element(1), value: "Hi".to_owned() }).await;
    let typed = helper.act(Action::Type { window: WINDOW, text: " there".to_owned(), into: Some(Element(1)) }).await;
    let clicked = helper.act(Action::Click { window: WINDOW, at: Spot::Element(Element(2)) }).await;
    let scrolled = helper.act(Action::Scroll { window: WINDOW, direction: ScrollDirection::Down, at: None }).await;
    let after = helper.act(read()).await;

    assert_eq!(opened.summary, "Opened TextEdit");
    assert!(opened.text.contains("- window 1: \"notes.txt\", 800 by 600"), "{}", opened.text);
    assert!(first.text.contains(r#"[1] AXTextArea = "/a/notes.txt""#), "{}", first.text);
    assert_eq!((set.summary.as_str(), typed.summary.as_str()), ("Set a value in TextEdit", "Typed in TextEdit"));
    assert_eq!(
        (clicked.summary.as_str(), scrolled.summary.as_str()),
        ("Clicked OK in TextEdit", "Scrolled down in TextEdit")
    );
    assert!(after.text.contains(r#"[1] AXTextArea = "Hi there""#), "{}", after.text);
    assert!([&opened, &first, &set, &typed, &clicked, &scrolled, &after].iter().all(|answer| !answer.failed));
}

/// What the chat hasn't seen fails, saying what to do first, and so does a line that isn't an action.
#[tokio::test]
async fn a_window_element_or_line_the_helper_cant_place_says_what_to_do() {
    let mut helper = Helper::ready().await;

    let listed = helper.act(Action::Windows { app: None }).await;
    let unopened = helper.act(read()).await;
    helper.act(Action::Open { app: "TextEdit".to_owned(), files: Vec::new() }).await;
    let unread = helper.act(Action::Click { window: WINDOW, at: Spot::Element(Element(2)) }).await;
    let garbled = helper.said(r#"{"action":"fly"}"#).await;

    assert_eq!(listed.text, "This chat hasn't opened an app. Open one first.");
    assert_eq!(unopened.text, "Window 1 isn't one of the apps this chat opened. List their windows for theirs.");
    assert_eq!(unread.text, "[2] isn't in the window's last read. Read it again for its elements' numbers.");
    assert_eq!(garbled.summary, "Couldn't read what to do");
    assert!([&listed, &unopened, &unread, &garbled].iter().all(|answer| answer.failed));
}
