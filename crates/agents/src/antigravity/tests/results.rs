#![cfg(test)]
//! What came back from a call, where `calls` has the calls themselves.

use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::{CommandOutput, Ended, FileOutcome, Truncated};
use protocol::event::{FileChange, Hunk, HunkLine, LineMark};
use serde_json::json;

use crate::acp::{SessionUpdate, ToolCallWire, ToolStatusWire, parse_session_update};
use crate::antigravity::calls::{translate_call, translate_output};

/// What `agy` says before a command's output is told apart from it, as `envelope` reads it.
#[test]
fn a_commands_result_says_how_long_it_took_and_where_the_rest_of_a_long_one_is() {
    let wire = ToolCallWire {
        tool_call_id: "c3".into(),
        status: Some(ToolStatusWire::Completed),
        name: Some("run_command".into()),
        args: Some(json!({ "CommandLine": "seq 1 40000" })),
        raw_output: Some(json!({
            "exit_code": 0,
            "output": "The tool's output was truncated due to being too long. You can find the full output in a file at \
                       file:///brain/steps/8/output.txt.\n\nHere is a preview with the middle of the output \
                       truncated:\nDuration: 1m5s\nCommand exited with code 0.\n\nCommand output:\n1\n<truncated 39998 \
                       lines>\n40000\n"
        })),
        ..ToolCallWire::default()
    };

    let output = translate_output(&translate_call(&wire), &wire, false, false);

    let expected = CommandOutput {
        output: "1\n<truncated 39998 lines>\n40000\n".into(),
        exit_code: Some(0),
        ended: Ended::Exited,
        took_ms: Some(65_000),
        truncated: Some(Truncated { full_at: Some("/brain/steps/8/output.txt".into()) }),
    };
    assert_eq!(output, CallOutput::Command(expected));
}

#[test]
fn a_failed_commands_string_output_keeps_its_exit_code() {
    let cmd_wire = ToolCallWire {
        tool_call_id: "c2".into(),
        status: Some(ToolStatusWire::Failed),
        name: Some("run_command".into()),
        args: Some(json!({ "CommandLine": "exit 7" })),
        raw_output: Some(json!("Command exited with code 7.\n\nCommand output:\nboom\n")),
        ..ToolCallWire::default()
    };
    let call = translate_call(&cmd_wire);
    let CallOutput::Command(out) = translate_output(&call, &cmd_wire, false, false) else {
        panic!("expected command out")
    };
    assert_eq!(out.output, "boom\n");
    assert_eq!(out.exit_code, Some(7));
}

/// A finished call as `agy` sends it, read as the adapter reads one.
fn finished(name: &str, args: &serde_json::Value, status: &str, result: &serde_json::Value) -> ToolCallWire {
    let mut update = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c", "name": name, "args": args });
    update["status"] = status.into();
    update.as_object_mut().unwrap().extend(result.as_object().unwrap().clone());
    let SessionUpdate::ToolCallUpdate(wire) = parse_session_update(&json!({ "update": update })) else {
        panic!("{update}")
    };
    wire
}

#[test]
fn a_call_that_changed_a_file_says_which_lines_from_the_files_text_before_and_after() {
    let path = "/w/a.txt";
    let changing = |old: Option<&str>, new: &str| {
        let mut diff = json!({ "type": "diff", "path": path, "newText": new });
        if let Some(old) = old {
            diff["oldText"] = old.into();
        }
        json!({ "rawOutput": {}, "content": [diff] })
    };
    let edit_args = json!({ "Path": path, "Target": "plain\n", "Replacement": "plainer\n" });
    let edit = |status: &str, result| finished("edit_file", &edit_args, status, &result);
    let write = |args, result| finished("write_file", &args, "completed", &result);
    let output = |wire: &ToolCallWire| translate_output(&translate_call(wire), wire, false, false);
    let changed = |change| {
        let file = FileOutcome { path: path.into(), change, moved_to: None, diagnostics: Vec::new() };
        CallOutput::Changed { files: vec![file] }
    };
    let hunk = |lines: &[(LineMark, &str)]| {
        let lines = lines.iter().map(|(mark, text)| HunkLine { mark: *mark, text: (*text).into() }).collect();
        Some(FileChange::Changed { hunks: vec![Hunk { old_start: 1, new_start: 1, lines }] })
    };
    let (same, removed, added) = (LineMark::Same, LineMark::Removed, LineMark::Added);

    let edited = edit("completed", changing(Some("first\nplain\nlast\n"), "first\nplainer\nlast\n"));
    let made = write(json!({ "Path": path, "Content": "new\n" }), changing(None, "new\n"));
    let added_to = json!({ "Path": path, "Content": "tail\n", "Append": true });
    let added_to = write(added_to, changing(Some("first\n"), "first\ntail\n"));
    let large = edit("completed", json!({}));
    let why = "target content not found in the file";
    let text = json!({ "type": "content", "content": { "type": "text", "text": why } });
    let failed = edit("failed", json!({ "rawOutput": why, "content": [text] }));

    let lines = [(same, "first"), (removed, "plain"), (added, "plainer"), (same, "last")];
    assert_eq!(output(&edited), changed(hunk(&lines)));
    assert_eq!(output(&made), changed(Some(FileChange::Created)));
    let lines = [(same, "first"), (added, "tail")];
    assert_eq!(output(&added_to), changed(hunk(&lines)), "a write that adds to a file is no write of the whole of it");
    assert_eq!(output(&large), changed(None), "`agy` leaves out what it did to a large file");
    assert_eq!(output(&failed), CallOutput::Words { text: why.into() }, "why it failed is what came back");
}

#[test]
fn stopped_commands_distinguish_kills_and_cancels_from_exits_denials_and_spawn_errors() {
    let cmd_wire = |raw_output: Option<serde_json::Value>| ToolCallWire {
        tool_call_id: "c".into(),
        status: Some(ToolStatusWire::Failed),
        name: Some("run_command".into()),
        args: Some(json!({ "CommandLine": "sleep 30" })),
        raw_output,
        ..ToolCallWire::default()
    };
    let call = translate_call(&cmd_wire(None));
    let out = |wire: &ToolCallWire, cancelling: bool, denied: bool| {
        let out = translate_output(&call, wire, cancelling, denied);
        let CallOutput::Command(out) = out else { panic!("expected command output, got {out:?}") };
        out
    };

    let killed = out(&cmd_wire(Some(json!({ "output": "" }))), false, false);
    assert_eq!((killed.ended, killed.exit_code), (Ended::Stopped, None), "manage_task kill sends empty output");

    let killed_with_output = out(
        &cmd_wire(Some(json!({
            "exit_code": -1,
            "output": "Command was terminated by signal or canceled.\n\nCommand output:\nstart\r\n"
        }))),
        false,
        false,
    );
    assert_eq!(
        (killed_with_output.ended, killed_with_output.exit_code, killed_with_output.output.as_str()),
        (Ended::Stopped, None, "start\r\n"),
        "`agy` 1.6.1 says it killed a command before what the command had printed"
    );

    let cancelled = out(&cmd_wire(Some(json!({ "output": "partial\n" }))), true, false);
    assert_eq!((cancelled.ended, cancelled.exit_code), (Ended::Stopped, None));

    let silent_exit = out(
        &cmd_wire(Some(json!({
            "exit_code": 1,
            "output": "Created At: 2026-11-14T19:00:00Z\nCompleted At: 2026-11-14T19:00:01Z\nCommand exited with code 1.\nNo output from the command."
        }))),
        false,
        false,
    );
    assert_eq!((silent_exit.ended, silent_exit.exit_code, silent_exit.output.as_str()), (Ended::Exited, Some(1), ""));

    let exited_during_cancel =
        out(&cmd_wire(Some(json!("Command exited with code 7.\n\nCommand output:\nboom\n"))), true, false);
    assert_eq!((exited_during_cancel.ended, exited_during_cancel.exit_code), (Ended::Exited, Some(7)));

    let denied_during_cancel = out(&cmd_wire(Some(json!({ "output": "" }))), true, true);
    assert_eq!(denied_during_cancel.ended, Ended::Exited);

    let spawn_err = out(&cmd_wire(Some(json!("fork/exec /bin/zsh: resource temporarily unavailable"))), false, false);
    assert_eq!((spawn_err.ended, spawn_err.exit_code), (Ended::Exited, None));

    let no_payload = out(&cmd_wire(None), false, false);
    assert_eq!((no_payload.ended, no_payload.exit_code), (Ended::Exited, None));

    let null_payload = out(&cmd_wire(Some(serde_json::Value::Null)), false, false);
    assert_eq!((null_payload.ended, null_payload.exit_code, null_payload.output.as_str()), (Ended::Exited, None, ""));

    let json_err = out(&cmd_wire(Some(json!({ "error": "invalid arguments" }))), false, false);
    assert_eq!(
        (json_err.ended, json_err.exit_code, json_err.output.as_str()),
        (Ended::Exited, None, "{\"error\":\"invalid arguments\"}")
    );
}
