//! Stands in for Chrome on its debugging pipe. It reads commands from the pipe as Chrome does, on descriptors 3 and 4,
//! or the handles `--remote-debugging-io-pipes` names, each ended by a NUL. It answers `Browser.getVersion` with a
//! headless user agent, or the one `--user-agent` gives, and `Browser.close` by exiting. It keeps contexts and tabs as
//! Chrome does, for the commands the hub's sessions send: a tab made in a context is attached, as
//! `Target.setAutoAttach` has Chrome do, before the answer that made it, and detached as it or its context closes. A
//! tab answers `Page.enable`, `Page.setLifecycleEventsEnabled`, `Page.bringToFront`, `Network.enable`,
//! `Network.disable` and `Input.dispatchKeyEvent` as Chrome does, though a key it's sent does nothing and it says no
//! request, `Page.captureScreenshot` with [`SCREENSHOT`], and `Runtime.evaluate`, whatever it's asked to run, with what
//! the hub reads of a page, said of the address it shows. `Page.navigate` goes to its address at once, saying the
//! events of a page that loaded, but for [`GOES_TO_A_FILE`], which shows [`A_FILE`], as a tab that went back to a file
//! would. `Page.getNavigationHistory` lists each address the tab showed. `Target.getTargetInfo` says the address it
//! shows, which is its title too, as Chrome's is for a page without one. It refuses every other command. It writes a
//! line of JSON to `standin-record.jsonl` beside itself for its arguments, process ID and `BREAKPAD_DUMP_LOCATION`,
//! where Chrome writes crash reports, as it starts, and for each command, with the target of the tab it was sent to.
#![expect(clippy::unwrap_used, reason = "a test program whose failure must fail its caller")]

use std::fs::{File, OpenOptions};
use std::io::{BufRead as _, BufReader, Write as _};

use serde_json::{Value, json};

const VERSION: &str = "158.0.8127.107";
const HEADLESS: &str =
    "Mozilla/5.0 (Stand-in) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/158.0.0.0 Safari/537.36";

/// A PNG 4 pixels wide and 3 high, in base64, as Chrome sends one.
const SCREENSHOT: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAQAAAADCAIAAAA7ljmRAAAAEElEQVR4nGNQSDgARww4OQAdNg8BkwvKGAAAAABJRU5ErkJggg==";

/// An address a tab given it shows [`A_FILE`] for, so a test can see what the hub does with a tab at an address it
/// never opens.
const GOES_TO_A_FILE: &str = "https://goes-to-a-file.invalid/";
const A_FILE: &str = "file:///etc/hosts";

/// A tab, by its target, the session it's attached in, and its context, with each address it has shown, the last of
/// which it shows.
struct Tab {
    target: String,
    session: String,
    context: String,
    history: Vec<Value>,
}

/// What the stand-in keeps, as Chrome would.
struct Browser {
    user_agent: String,
    tabs: Vec<Tab>,
    /// IDs given so far, each named for the process too, since a browser started again never gives one it gave before.
    made: u32,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dumps = std::env::var_os("BREAKPAD_DUMP_LOCATION").map(|dumps| dumps.to_string_lossy().into_owned());
    record(&json!({ "args": args, "pid": std::process::id(), "dumps": dumps }));
    let given = |switch: &str| args.iter().find_map(|arg| arg.strip_prefix(switch)).map(str::to_string);
    let (reads, writes) = match given("--remote-debugging-io-pipes=") {
        Some(pipes) => {
            let (reads, writes) = pipes.split_once(',').unwrap();
            (reads.parse().unwrap(), writes.parse().unwrap())
        }
        None => (3, 4),
    };
    let user_agent = given("--user-agent=").unwrap_or_else(|| HEADLESS.to_string());
    let (commands, mut replies) = (BufReader::new(pipe(reads)), pipe(writes));
    let mut browser = Browser { user_agent, tabs: Vec::new(), made: 0 };
    for command in commands.split(0) {
        let command: Value = serde_json::from_slice(&command.unwrap()).unwrap();
        let tab = browser.tabs.iter().position(|tab| command["sessionId"] == tab.session);
        let target = tab.map(|tab| browser.tabs[tab].target.clone());
        record(&json!({
            "method": command["method"],
            "session": command["sessionId"],
            "target": target,
            "params": command["params"],
        }));
        let mut said = Vec::new();
        let method = command["method"].as_str().unwrap_or_default();
        let mut reply = match browser.answer(method, tab, &command["params"], &mut said) {
            Ok(result) => json!({ "result": result }),
            Err(error) => json!({ "error": error }),
        };
        reply["id"] = command["id"].clone();
        if let Some(session) = command.get("sessionId") {
            reply["sessionId"] = session.clone();
        }
        for message in said.iter().chain([&reply]) {
            replies.write_all(&serde_json::to_vec(message).unwrap()).unwrap();
            replies.write_all(b"\0").unwrap();
        }
        if command["method"] == "Browser.close" {
            return;
        }
    }
}

impl Browser {
    /// What `method` is answered with, after the events it has the browser say first. `tab` is the one it was sent
    /// to, by its place in [`Browser::tabs`].
    fn answer(
        &mut self,
        method: &str,
        tab: Option<usize>,
        params: &Value,
        said: &mut Vec<Value>,
    ) -> Result<Value, Value> {
        if let Some(answered) = tab.and_then(|tab| self.tabs[tab].answer(method, params, said)) {
            return answered;
        }
        match method {
            "Browser.getVersion" => Ok(json!({
                "protocolVersion": "1.3",
                "product": format!("Chrome/{VERSION}"),
                "userAgent": self.user_agent,
            })),
            "Browser.close"
            | "Target.setAutoAttach"
            | "Browser.setDownloadBehavior"
            | "Runtime.runIfWaitingForDebugger" => Ok(json!({})),
            "Target.getTargetInfo" => {
                let tab = self.tabs.iter().find(|tab| params["targetId"] == tab.target);
                let tab = tab.ok_or_else(|| json!({ "code": -32602, "message": "No target with given id found" }))?;
                let info = json!({ "targetId": tab.target, "type": "page", "url": tab.url(), "title": tab.url() });
                Ok(json!({ "targetInfo": info }))
            }
            "Target.createBrowserContext" => Ok(json!({ "browserContextId": self.id("context") })),
            "Target.createTarget" => {
                let context = params["browserContextId"].as_str().unwrap().to_string();
                let (target, session) = (self.id("target"), self.id("session"));
                let tab = Tab { target, session, context, history: vec![params["url"].clone()] };
                let info = json!({ "targetId": tab.target, "type": "page", "url": params["url"], "browserContextId": tab.context });
                let attached = json!({ "sessionId": tab.session, "targetInfo": info, "waitingForDebugger": true });
                said.push(json!({ "method": "Target.attachedToTarget", "params": attached }));
                let answer = json!({ "targetId": tab.target });
                self.tabs.push(tab);
                Ok(answer)
            }
            "Target.closeTarget" => {
                self.close(said, |tab| params["targetId"] == tab.target);
                Ok(json!({ "success": true }))
            }
            "Target.disposeBrowserContext" => {
                self.close(said, |tab| params["browserContextId"] == tab.context);
                Ok(json!({}))
            }
            method => Err(json!({ "code": -32601, "message": format!("'{method}' wasn't found") })),
        }
    }

    fn id(&mut self, of: &str) -> String {
        self.made += 1;
        format!("{of}-{}-{}", std::process::id(), self.made)
    }

    /// Detaches each tab `closing` picks, as Chrome does once it has closed.
    fn close(&mut self, said: &mut Vec<Value>, closing: impl Fn(&Tab) -> bool) {
        for tab in self.tabs.extract_if(.., |tab| closing(tab)) {
            let detached = json!({ "sessionId": tab.session, "targetId": tab.target });
            said.push(json!({ "method": "Target.detachedFromTarget", "params": detached }));
        }
    }
}

impl Tab {
    fn url(&self) -> &Value {
        self.history.last().unwrap()
    }

    /// What a command sent in the tab's session is answered with, if it's one only a tab answers.
    fn answer(&mut self, method: &str, params: &Value, said: &mut Vec<Value>) -> Option<Result<Value, Value>> {
        Some(Ok(match method {
            "Page.enable"
            | "Page.setLifecycleEventsEnabled"
            | "Page.bringToFront"
            | "Network.enable"
            | "Network.disable"
            | "Input.dispatchKeyEvent" => json!({}),
            "Page.captureScreenshot" => json!({ "data": SCREENSHOT }),
            "Runtime.evaluate" => {
                let url = self.url();
                let read = json!({
                    "address": url, "title": url, "text": "The stand-in's page.", "loading": false,
                    "status": 200, "challenge": false, "refused": false,
                });
                json!({ "result": { "type": "object", "value": read } })
            }
            "Page.navigate" => {
                let url = if params["url"] == GOES_TO_A_FILE { json!(A_FILE) } else { params["url"].clone() };
                self.history.push(url.clone());
                let (frame, session) = (&self.target, &self.session);
                for (method, params) in [
                    ("Page.frameNavigated", json!({ "frame": { "id": frame, "url": url } })),
                    ("Page.frameStoppedLoading", json!({ "frameId": frame })),
                    ("Page.lifecycleEvent", json!({ "frameId": frame, "name": "networkAlmostIdle" })),
                ] {
                    said.push(json!({ "method": method, "params": params, "sessionId": session }));
                }
                json!({ "frameId": frame })
            }
            "Page.getNavigationHistory" => {
                let entries: Vec<Value> =
                    self.history.iter().enumerate().map(|(id, url)| json!({ "id": id, "url": url })).collect();
                json!({ "currentIndex": self.history.len() - 1, "entries": entries })
            }
            _ => return None,
        }))
    }
}

fn record(line: &Value) {
    let path = std::env::current_exe().unwrap().with_file_name("standin-record.jsonl");
    let mut file = OpenOptions::new().create(true).append(true).open(path).unwrap();
    writeln!(file, "{line}").unwrap();
}

#[cfg(unix)]
fn pipe(number: u32) -> File {
    use std::os::fd::FromRawFd as _;
    // SAFETY: the program that started this one put its pipe there, and nothing else here owns it.
    unsafe { File::from_raw_fd(i32::try_from(number).unwrap()) }
}

#[cfg(windows)]
fn pipe(number: u32) -> File {
    use std::os::windows::io::FromRawHandle as _;
    let handle = std::ptr::with_exposed_provenance_mut(usize::try_from(number).unwrap());
    // SAFETY: the program that started this one gave it this handle to its pipe, and nothing else here owns it.
    unsafe { File::from_raw_handle(handle) }
}
