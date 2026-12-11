use std::path::Path;

use crate::settings::flag;

struct Added {
    flag: &'static str,
    /// What the real CLI calls it when its file isn't there.
    called: &'static str,
    kept: &'static str,
}

const ADDED: [Added; 2] = [
    Added { flag: "--append-system-prompt-file", called: "Append system prompt", kept: "last-system-prompt" },
    Added {
        flag: "--append-subagent-system-prompt-file",
        called: "Append subagent system prompt",
        kept: "last-subagent-system-prompt",
    },
];

/// Keeps a copy of each file, since the adapter removes it once the agent exits. Exits as the real CLI does, before
/// anything else, when a file isn't there.
pub(crate) fn keep(args: &[String], state: &Path) {
    for Added { flag: name, called, kept } in ADDED {
        let kept = state.join(kept);
        let Some(file) = flag(args, name) else {
            let _ = std::fs::remove_file(kept);
            continue;
        };
        let Ok(text) = std::fs::read_to_string(&file) else {
            eprintln!("Error: {called} file not found: {file}");
            std::process::exit(1);
        };
        std::fs::write(kept, text).unwrap();
    }
}
