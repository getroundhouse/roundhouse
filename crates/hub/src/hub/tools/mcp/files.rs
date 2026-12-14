use protocol::attachment::MAX_PER_PROMPT;
use protocol::prompt::PromptProblem;
use serde_json::{Map, Value};

pub(super) fn schema() -> Value {
    serde_json::json!({ "type": "array", "items": { "type": "string" }, "maxItems": MAX_PER_PROMPT,
        "description": "Files in your worktree that the prompt carries, by path." })
}

const NOT_PATHS: &str = "files is a list of paths";

/// The paths the input `files` gives, with `null` as none, or why they're refused, as a sentence without its full stop.
pub(super) fn paths(args: &Map<String, Value>) -> Result<Vec<String>, String> {
    let named = match args.get("files") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(named)) => named,
        Some(_) => return Err(NOT_PATHS.into()),
    };
    let paths: Option<Vec<String>> = named.iter().map(|path| path.as_str().map(str::to_string)).collect();
    let paths = paths.ok_or(NOT_PATHS)?;
    if paths.len() > MAX_PER_PROMPT {
        return Err(PromptProblem::TooManyFiles.to_string());
    }
    Ok(paths)
}
