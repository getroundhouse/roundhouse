use protocol::frame;
use protocol::model::{ChangeStatus, ChangeSummary, ChangedFile, FileVersion, LineCounts};

use super::keeps_its_form;
#[test]
fn a_summary_of_changes_keeps_its_form() {
    let renamed = ChangedFile {
        path: "b.rs".into(),
        from: Some("a.rs".into()),
        status: ChangeStatus::Renamed,
        lines: Some(LineCounts { added: 2, removed: 1 }),
        version: Some(FileVersion::from("0123abcd".to_string())),
        name_not_utf8: false,
    };
    let deleted = ChangedFile {
        path: "c.png".into(),
        from: None,
        status: ChangeStatus::Deleted,
        lines: None,
        version: None,
        name_not_utf8: false,
    };
    let summary = ChangeSummary::new("c1".into(), vec![renamed, deleted]);

    keeps_its_form(
        &summary,
        concat!(
            r#"{"base_commit":"c1","lines":{"added":2,"removed":1},"files":["#,
            r#"{"path":"b.rs","from":"a.rs","status":"renamed","lines":{"added":2,"removed":1},"version":"0123abcd"},"#,
            r#"{"path":"c.png","from":null,"status":"deleted","lines":null,"version":null}]}"#,
        ),
    );
}

/// A hub from before the bound skips the count.
#[test]
fn a_summary_says_how_many_files_it_leaves_out_and_one_from_before_the_bound_leaves_none() {
    let summary = ChangeSummary { left_out: 12, ..ChangeSummary::new("c1".into(), Vec::new()) };
    let before = r#"{"base_commit":"c1","lines":{"added":0,"removed":0},"files":[]}"#;

    keeps_its_form(
        &summary,
        concat!(r#"{"base_commit":"c1","lines":{"added":0,"removed":0},"files":[],"#, r#""left_out":12}"#),
    );
    let read: ChangeSummary = frame::decode(before.as_bytes()).unwrap();
    assert_eq!(read.left_out, 0);
}

#[test]
fn a_changed_file_whose_name_isn_t_utf_8_is_marked_and_one_from_before_the_mark_reads_as_unmarked() {
    let marked = ChangedFile {
        path: "caf\u{fffd}.txt".into(),
        from: None,
        status: ChangeStatus::Untracked,
        lines: Some(LineCounts { added: 1, removed: 0 }),
        version: Some(FileVersion::from("0123abcd".to_string())),
        name_not_utf8: true,
    };
    let form = |mark: &str| {
        let file = r#"{"path":"caf�.txt","from":null,"status":"untracked","lines":{"added":1,"removed":0},"#;
        format!(r#"{file}"version":"0123abcd"{mark}}}"#)
    };

    keeps_its_form(&marked, &form(r#","name_not_utf8":true"#));
    let before = form("");
    let read: ChangedFile = frame::decode(before.as_bytes()).unwrap();
    assert_eq!(read, ChangedFile { name_not_utf8: false, ..marked });
}

#[test]
fn a_changed_file_from_a_newer_hub_reads_with_what_this_build_knows() {
    let line = br#"{"path":"d","status":"copied","mode":"executable"}"#;

    let file: ChangedFile = frame::decode(line).unwrap();

    assert_eq!(file.status, ChangeStatus::Unknown);
    assert_eq!((file.from, file.lines, file.version), (None, None, None), "fields it left out");
}
