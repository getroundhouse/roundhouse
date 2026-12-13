use protocol::link::Link;
use protocol::worker::reads::{
    DiffPage, DiffRead, FileRead, Machine, PatchRead, ReadWorkspaceDiff, TARGET_ANSWER_BYTES, WorkspaceDiffRead,
};
use serde_json::{Value, json};

use super::values::{optional, size, time};

pub(super) fn diff(result: WorkspaceDiffRead, ask: &ReadWorkspaceDiff) -> Result<Value, Value> {
    match result {
        WorkspaceDiffRead::Read { diff } => Ok(answer(&diff, ask)),
        WorkspaceDiffRead::Creating => Err(
            json!({"code":"workspace_creating","message":"The workspace has no worktree yet. Try again after creation."}),
        ),
        WorkspaceDiffRead::Archived { branch } => Err(
            json!({"code":"workspace_archived","branch":branch,"message":"The worktree is gone. Its branch keeps committed changes."}),
        ),
        WorkspaceDiffRead::Archiving => {
            Err(json!({"code":"workspace_archiving","message":"The workspace is being archived."}))
        }
        WorkspaceDiffRead::Restoring => Err(
            json!({"code":"workspace_restoring","message":"The workspace is being restored. Try again when it is ready."}),
        ),
        WorkspaceDiffRead::BaseChanged => {
            Err(json!({"code":"base_changed","message":"The base changed. Read the changes again without after."}))
        }
        WorkspaceDiffRead::Unknown => {
            Err(json!({"code":"unknown","message":"Roundhouse couldn't read the workspace's changes."}))
        }
    }
}

fn answer(diff: &DiffRead, ask: &ReadWorkspaceDiff) -> Value {
    let mut header = json!({"workspace":Link::Workspace(diff.workspace.clone()).to_string(),"base":diff.base});
    if let Some(machine) = diff.machine {
        header["machine"] = json!(machine);
        header["message"] = json!(match machine {
            Machine::Starting => "The workspace's machine is starting. Retry this call when it is ready.",
            Machine::NotConnected => "The machine isn't connected. Retry this call when it reconnects.",
            Machine::Unknown => "The machine is unavailable. Retry this call later.",
        });
    }
    let Some(page) = &diff.page else {
        header["summary"] = json!("unavailable");
        return header;
    };
    header["observed_at"] = json!(time(page.observed_at_ms));
    header["total_files"] = json!(page.total_files);
    header["added"] = json!(page.lines.added);
    header["removed"] = json!(page.lines.removed);
    if diff.machine.is_some() {
        header["cached"] = json!(true);
    }
    if !ask.paths.is_empty() {
        return selected(page, ask, header);
    }
    let complete = page.remaining == 0 && !page.files.iter().any(|f| matches!(f.patch, PatchRead::TooLarge));
    let mut body = listed(page, ask, header.clone(), complete);
    if complete && (body.get("after").is_some() || size(&body) > TARGET_ANSWER_BYTES) {
        body = listed(page, ask, header, false);
    }
    if diff.machine.is_none() {
        suggest(&mut body);
    }
    body
}

fn listed(page: &DiffPage, ask: &ReadWorkspaceDiff, header: Value, patches: bool) -> Value {
    let mut previous = ask.listed_at();
    let groups = page.files.iter().enumerate().map(|(i, entry)| {
        let left = page.remaining + u64::try_from(page.files.len() - i - 1).unwrap_or_default();
        let next = (left > 0).then(|| {
            let (at, occurrence) = entry.file.position_after(previous.as_ref());
            let mut after = json!({"base_commit":page.base_commit, "path":at.path, "untracked":at.untracked});
            if at.path.contains(char::REPLACEMENT_CHARACTER) {
                after["occurrence"] = json!(occurrence);
            }
            previous = Some((at, occurrence));
            json!({"remaining":left, "after":after})
        });
        ([file(entry, patches)], next)
    });
    super::pages::page(header, |body| &mut body["files"], groups)
}

fn selected(page: &DiffPage, ask: &ReadWorkspaceDiff, header: Value) -> Value {
    let groups = page.files.chunk_by(|a, b| a.selected == b.selected).map(|group| {
        let next = group[0]
            .selected
            .filter(|&n| n < ask.paths.len())
            .map(|n| json!({"after":{"base_commit":page.base_commit,"paths_read":n}}));
        (group.iter().map(|e| file(e, true)), next)
    });
    let mut answer = super::pages::page(header, |body| &mut body["files"], groups);
    trim_patches(&mut answer);
    answer
}

fn trim_patches(body: &mut Value) {
    let mut bytes = size(body);
    let Some(entries) = body["files"].as_array_mut() else { return };
    for entry in entries.iter_mut().rev() {
        if bytes <= TARGET_ANSWER_BYTES {
            break;
        }
        let Some(patch) = entry["patch"].as_str() else { continue };
        let previous =
            entry.get("omitted_lines").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
        let total = patch.lines().count() + previous;
        let old = size(entry);
        let previous_size = if previous == 0 { 0 } else { ",\"omitted_lines\":".len() + previous.to_string().len() };
        let base = bytes - size(&entry["patch"]) + 2 - previous_size;
        let mut used = base;
        let mut kept = 0;
        let mut end = 0;
        for line in patch.split_inclusive('\n') {
            used += size(&json!(line)) - 2;
            if used + ",\"omitted_lines\":".len() + (total - kept - 1).to_string().len() > TARGET_ANSWER_BYTES {
                break;
            }
            kept += 1;
            end += line.len();
        }
        entry["patch"] = json!(&patch[..end]);
        if total > kept {
            entry["omitted_lines"] = json!(total - kept);
        }
        bytes = bytes - old + size(entry);
    }
}

fn file(e: &FileRead, patches: bool) -> Value {
    let f = &e.file;
    let mut entry = optional(json!({"path":f.path,"change":f.status,"from":f.from,
        "added":f.lines.map(|l|l.added),"removed":f.lines.map(|l|l.removed)}));
    let omitted = match &e.patch {
        PatchRead::Text { patch, omitted_lines } if patches => {
            entry["patch"] = json!(patch);
            if *omitted_lines > 0 {
                entry["omitted_lines"] = json!(omitted_lines);
            }
            return entry;
        }
        PatchRead::Unchanged => return json!({"path":f.path,"change":"unchanged"}),
        PatchRead::Text { .. } | PatchRead::TooLarge => "too_large",
        PatchRead::InvalidPathEncoding => "invalid_path_encoding",
        PatchRead::OutOfTime => "out_of_time",
        PatchRead::Binary => "binary",
        PatchRead::Unknown => "unknown",
    };
    entry["patch_omitted"] = json!(omitted);
    entry
}

fn suggest(body: &mut Value) {
    let Some(files) = body["files"].as_array() else { return };
    let paths: Vec<_> = files
        .iter()
        .filter(|f| matches!(f["patch_omitted"].as_str(), Some("too_large" | "out_of_time")))
        .map(|f| f["path"].clone())
        .collect();
    if paths.is_empty() {
        return;
    }
    let mut hint = json!({"next":{"paths":paths}});
    if paths.len() > 5 || size(body) + size(&hint) > TARGET_ANSWER_BYTES {
        hint = json!({"message":"Use paths to read selected patches."});
    }
    if size(body) + size(&hint) <= TARGET_ANSWER_BYTES
        && let (Some(map), Value::Object(extra)) = (body.as_object_mut(), hint)
    {
        map.extend(extra);
    }
}
