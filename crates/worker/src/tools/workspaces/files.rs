//! The files a start carries, which the agent names by path in its worktree. The agent chose each, so one it can't have
//! refuses the start, rather than the start going without it.

use std::collections::HashSet;
use std::io;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use protocol::attachment::{
    Attachment, AttachmentBytes, AttachmentProblem, MAX_BYTES_PER_FRAME, MAX_FILE_BYTES, MAX_PER_PROMPT, MediaType,
    NewAttachment, describe_size, file_name,
};
use protocol::model::AttachmentId;
use protocol::prompt::PromptProblem;
use serde_json::{Map, Value};

use crate::worktree_file;

const NOT_PATHS: &str = "files is a list of paths";

/// How much a start carries.
#[derive(Clone, Copy, Debug)]
pub(super) struct Limits {
    /// Of each file.
    pub(super) file_bytes: u64,
    /// Of its files together, which travel to the hub in the ask's frame.
    pub(super) together_bytes: u64,
}

impl Limits {
    pub(super) const OF_A_START: Limits = Limits { file_bytes: MAX_FILE_BYTES, together_bytes: MAX_BYTES_PER_FRAME };
}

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

/// Each file `paths` names in `worktree`, absolute or from its top, read whole within `limits`, once however often it's
/// named. Refused at the first that can't be, as a sentence without its full stop.
pub(super) async fn read(worktree: &Path, paths: Vec<String>, limits: Limits) -> Result<Vec<NewAttachment>, String> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let worktree = worktree.to_path_buf();
    let reading = tokio::task::spawn_blocking(move || read_all(&worktree, &paths, limits));
    reading.await.unwrap_or_else(|e| Err(format!("couldn't read the files: {e}")))
}

fn read_all(worktree: &Path, paths: &[String], limits: Limits) -> Result<Vec<NewAttachment>, String> {
    let (mut read, mut found) = (Vec::new(), HashSet::new());
    let mut left = limits.together_bytes;
    for (at, path) in paths.iter().enumerate() {
        let file = worktree_file::find(worktree, path).map_err(|e| e.message)?;
        if !found.insert(file.clone()) {
            continue;
        }
        let fits = |bytes: u64| {
            if bytes > limits.file_bytes {
                return Err(format!(
                    "{path} is bigger than {}, the most a file can be",
                    describe_size(limits.file_bytes)
                ));
            }
            if bytes > left {
                let together = limits.together_bytes - left + bytes + size_of(worktree, &paths[at + 1..], &found);
                return Err(format!(
                    "the files come to {}, and a start can carry at most {}. Leave some out, or commit them and start \
                     from that commit with base",
                    describe_size(together),
                    describe_size(limits.together_bytes),
                ));
            }
            Ok(())
        };
        let couldnt = |e: io::Error| format!("couldn't read {path}: {e}");
        let opened = std::fs::File::open(&file).map_err(couldnt)?;
        fits(opened.metadata().map_err(couldnt)?.len())?;
        // One byte past what fits, so a file that grew since is refused without being read whole.
        let mut bytes = Vec::new();
        (&opened).take(limits.file_bytes.min(left) + 1).read_to_end(&mut bytes).map_err(couldnt)?;
        let size_bytes = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        fits(size_bytes)?;
        let media_type = MediaType::sniff(&bytes);
        media_type.check(&bytes).map_err(|problem| refused_as(path, problem))?;
        left -= size_bytes;
        let id = AttachmentId::from(uuid::Uuid::new_v4().to_string());
        let attachment = Attachment { id, name: file_name(path), media_type, size_bytes };
        read.push(NewAttachment { attachment, data: AttachmentBytes::new(bytes) });
    }
    Ok(read)
}

/// The size of each file `paths` names that isn't one of `found`, as far as it can be told without reading them.
fn size_of(worktree: &Path, paths: &[String], found: &HashSet<PathBuf>) -> u64 {
    let mut counted = found.clone();
    let files = paths.iter().filter_map(|path| worktree_file::find(worktree, path).ok());
    let new = files.filter(|file| counted.insert(file.clone()));
    new.filter_map(|file| std::fs::metadata(file).ok()).map(|file| file.len()).sum()
}

/// Only an empty file is refused here, since the kind is the one its bytes have and the size is checked first. The
/// rest are in the hub's words.
fn refused_as(path: &str, problem: AttachmentProblem) -> String {
    match problem {
        AttachmentProblem::Empty => format!("{path} is empty"),
        AttachmentProblem::TooLarge { .. }
        | AttachmentProblem::NotWhatItSays { .. }
        | AttachmentProblem::Unsupported => problem.to_string(),
    }
}
