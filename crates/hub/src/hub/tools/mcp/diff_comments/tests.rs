use protocol::model::{DiffComment, DiffSide, Rev};
use serde_json::json;

use super::*;

fn comment(path: &str, side: DiffSide, line: u32, text: &str) -> DiffComment {
    DiffComment {
        id: "c".into(),
        workspace_id: "w".into(),
        path: path.into(),
        side,
        line,
        range: None,
        text: text.into(),
        created_at_ms: 0,
        rev: Rev::default(),
    }
}

#[test]
fn a_workspace_without_comments_returns_an_empty_list() {
    assert_eq!(describe(&[]), json!({"comments":[]}));
}

#[test]
fn the_side_and_multiline_text_of_each_comment_are_preserved_in_order() {
    let list = describe(&[
        comment("src/a.rs", DiffSide::New, 12, "Rename this"),
        comment("src/b.rs", DiffSide::Old, 3, "Why remove this?\nIt was used."),
    ]);

    assert_eq!(
        list,
        json!({"comments":[
            {"path":"src/a.rs","line":12,"side":"new","text":"Rename this"},
            {"path":"src/b.rs","line":3,"side":"old","text":"Why remove this?\nIt was used."}
        ]})
    );
}

#[test]
fn a_replacement_names_both_versions_for_the_agent() {
    use protocol::model::{CommentRange, LineSpan};

    let range = CommentRange {
        old: Some(LineSpan { first: 23, last: 25 }),
        new: Some(LineSpan { first: 23, last: 27 }),
        context: false,
    };
    let both = DiffComment { range: Some(range), ..comment("src/model.rs", DiffSide::New, 27, "Why this?") };
    assert_eq!(
        describe(&[both]),
        json!({"comments":[{
            "path":"src/model.rs","line":27,"side":"new","text":"Why this?",
            "range":{"old":{"first":23,"last":25},"new":{"first":23,"last":27}}
        }]})
    );
}
