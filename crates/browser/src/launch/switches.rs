use std::ffi::OsString;
use std::path::Path;

use process::PipeNumbers;

/// What headless Chrome is started with, so a page sees an ordinary Chrome, in every frame, and the browser asks
/// nothing of the machine. `docs/reference/chrome.md` has what each does, and what a page sees without it.
const SWITCHES: [&str; 9] = [
    "--headless=new",
    "--remote-debugging-pipe",
    // Keeps `navigator.webdriver` false, which is true whenever the pipe is in use.
    "--disable-blink-features=AutomationControlled",
    // Headless is otherwise 800 by 600.
    "--window-size=1440,900",
    "--no-first-run",
    "--no-default-browser-check",
    "--use-mock-keychain",
    "--password-store=basic",
    // No tab in the default session that nothing uses. A session's tab opens in a new window.
    "--no-startup-window",
];

/// `user_agent` is `None` only to ask the browser what it sends, as [`user_agent_with_a_window`] needs.
pub(super) fn switches(profile: &Path, user_agent: Option<&str>, pipes: PipeNumbers) -> Vec<OsString> {
    let mut switches: Vec<OsString> = SWITCHES.iter().map(OsString::from).collect();
    let mut profile_switch = OsString::from("--user-data-dir=");
    profile_switch.push(profile);
    switches.push(profile_switch);
    switches.extend(user_agent.map(|user_agent| format!("--user-agent={user_agent}").into()));
    switches.extend(pipe_switches(pipes));
    switches
}

/// The user agent Chrome sends when it isn't headless: the one it sends headless, for its own version, with
/// `HeadlessChrome` as Chrome. A user agent naming another version than the browser's would itself be a sign of
/// automation, so it's never written down.
pub(super) fn user_agent_with_a_window(headless: &str) -> String {
    headless.replace("HeadlessChrome/", "Chrome/")
}

/// Chrome reads its pipe on descriptors 3 and 4, as it's started with.
#[cfg(unix)]
fn pipe_switches(_pipes: PipeNumbers) -> Vec<OsString> {
    Vec::new()
}

/// Chrome is told the values of the handles it inherits, as Chromium's `AdoptPipes` reads them: the one it reads, then
/// the one it writes.
#[cfg(windows)]
fn pipe_switches(pipes: PipeNumbers) -> Vec<OsString> {
    vec![format!("--remote-debugging-io-pipes={},{}", pipes.reads, pipes.writes).into()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_agent_is_chromes_own_with_headless_taken_out() {
        let headless = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/158.0.0.0 Safari/537.36";

        let with_a_window = user_agent_with_a_window(headless);

        let expected =
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36";
        assert_eq!(with_a_window, expected);
    }
}
