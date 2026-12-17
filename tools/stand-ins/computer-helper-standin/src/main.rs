//! Stands in for the daemon as a chat's helper: the helper as it ships, with the pretend apps of
//! `computer_helper::scripted` in place of Cua's driver, which also says what a test can ask of them. Given `ready`, it
//! serves. Given `refuses` and why, it says it can't use apps, and given a file after that, only until the file exists,
//! as a machine that gains what it lacked. Given `silent`, it says nothing, as a helper whose driver never starts.
//! Given `held` and a folder, it waits there before saying it's ready.

use std::io::BufRead as _;

fn main() -> std::io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let mut args = std::env::args().skip(1);
    let refused = match args.next().as_deref() {
        Some("ready") => None,
        Some("held") => {
            let folder = std::path::PathBuf::from(args.next().unwrap_or_else(|| panic!("held needs a folder")));
            runtime.block_on(computer_helper::scripted::held(&folder)).map_err(std::io::Error::other)?;
            None
        }
        Some("refuses") => {
            let why = args.next().unwrap_or_default();
            let gained = args.next().is_some_and(|file| std::path::Path::new(&file).exists());
            (!gained).then_some(why)
        }
        Some("silent") => return std::io::stdin().lock().lines().try_for_each(|line| line.map(drop)),
        other => panic!("a stand-in helper is given `ready`, `held`, `refuses` or `silent`, not {other:?}"),
    };
    let input = tokio::io::BufReader::new(tokio::io::stdin());
    runtime.block_on(computer_helper::scripted::serve(refused, input, tokio::io::stdout()))
}
